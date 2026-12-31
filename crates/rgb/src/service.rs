use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{debug, error, info};

use crate::protocol::{Client, Color};

const RECONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Turns a LED name of OpenRGB into the name of the key.
pub type KeyMap = Rc<dyn Fn(&str) -> Result<String>>;

#[derive(Clone)]
pub struct RgbConfig {
    pub device_name: String,
    pub client_name: String,
    pub on_led: Color,
    pub off_led: Color,
    pub error_led: Color,
    pub server_addr: String,
    pub server_port: u16,
    pub key_map_fn: KeyMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    On,
    Off,
    Error,
}

/// Where key changes are sent, and the task that shows them.
type Session = (mpsc::UnboundedSender<(String, KeyState)>, JoinHandle<()>);

/// Keeps the connection to OpenRGB in the background. Needs a `LocalSet`.
#[derive(Default)]
pub struct RgbService {
    session: Option<Session>,
}

impl RgbService {
    /// Connects, or connects again with the new settings. `None` turns the lights off.
    pub fn setup(&mut self, config: Option<RgbConfig>) {
        self.teardown();
        self.session = config.map(|config| {
            let (updates, inbox) = mpsc::unbounded_channel();
            (updates, tokio::task::spawn_local(keep_connected(config, inbox)))
        });
    }

    pub fn update_color(&self, key: &str, state: KeyState) {
        if let Some((updates, _)) = &self.session {
            let _ = updates.send((key.to_owned(), state));
        }
    }

    pub fn teardown(&mut self) {
        if let Some((_, task)) = self.session.take() {
            task.abort();
        }
    }
}

async fn keep_connected(config: RgbConfig, mut updates: mpsc::UnboundedReceiver<(String, KeyState)>) {
    // survives a reconnect, so running shortcuts are lit again
    let mut states = HashMap::new();
    loop {
        let Err(e) = session(&config, &mut updates, &mut states).await else { return };
        error!("OpenRGB: {e:#}. Trying again in {}s", RECONNECT_TIMEOUT.as_secs());
        let retry = tokio::time::sleep(RECONNECT_TIMEOUT);
        tokio::pin!(retry);
        loop {
            tokio::select! {
                () = &mut retry => break,
                update = updates.recv() => match update {
                    Some((key, state)) => { states.insert(key, state); }
                    None => return,
                }
            }
        }
    }
}

/// Ends without an error when the service is gone.
async fn session(
    config: &RgbConfig,
    updates: &mut mpsc::UnboundedReceiver<(String, KeyState)>,
    states: &mut HashMap<String, KeyState>,
) -> Result<()> {
    let color = |state| match state {
        KeyState::On => config.on_led,
        KeyState::Off => config.off_led,
        KeyState::Error => config.error_led,
    };
    let mut client = Client::connect(&config.server_addr, config.server_port, &config.client_name).await?;
    'devices: loop {
        let devices = client.devices().await?;
        let names: Vec<_> = devices.iter().map(|d| d.name.as_str()).collect();
        debug!("RGB devices: {}", names.join(", "));
        let keyboard = devices
            .iter()
            .find(|d| d.name == config.device_name)
            .with_context(|| format!("device \"{}\" not found. There are: {}", config.device_name, names.join(", ")))?;
        // the order of LEDs isn't the same in all OpenRGB versions, so they're always looked up by name
        let mut leds = HashMap::new();
        let mut colors = Vec::new();
        for (index, led) in (0u32..).zip(&keyboard.leds) {
            let key = (config.key_map_fn)(led).with_context(|| format!("keyMapFn(\"{led}\")"))?;
            colors.push(color(states.get(&key).copied().unwrap_or(KeyState::Off)));
            leds.insert(key, index);
        }
        client.set_custom_mode(keyboard.id).await?;
        client.update_all_leds(keyboard.id, &colors).await?;
        info!("Connected to OpenRGB");
        loop {
            tokio::select! {
                changed = client.wait_for_changes() => {
                    changed?;
                    continue 'devices;
                }
                update = updates.recv() => {
                    let Some((key, state)) = update else { return Ok(()) };
                    if let Some(led) = leds.get(&key) {
                        client.update_single_led(keyboard.id, *led, color(state)).await?;
                    } else {
                        error!("The keyboard has no LED for the key \"{key}\"");
                    }
                    states.insert(key, state);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::LocalSet;

    use super::*;
    use crate::protocol::tests::keyboard;

    async fn read(stream: &mut TcpStream) -> (u32, u32, Vec<u8>) {
        let mut header = [0; 16];
        stream.read_exact(&mut header).await.unwrap();
        let number = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
        let mut body = vec![0; number(12) as usize];
        stream.read_exact(&mut body).await.unwrap();
        (number(4), number(8), body)
    }

    async fn write(stream: &mut TcpStream, command: u32, body: &[u8]) {
        let size = u32::try_from(body.len()).unwrap();
        let packet = [b"ORGB", &0u32.to_le_bytes()[..], &command.to_le_bytes(), &size.to_le_bytes(), body].concat();
        stream.write_all(&packet).await.unwrap();
    }

    /// Answers until the first color update and returns it.
    async fn handshake(stream: &mut TcpStream, leds: &[&str]) -> Vec<u8> {
        loop {
            let (device, command, body) = read(stream).await;
            match command {
                40 => write(stream, 40, &6u32.to_le_bytes()).await,
                50 => assert_eq!(body, b"RPC\0"),
                0 => write(stream, 0, &2u32.to_le_bytes()).await,
                1 if device == 0 => write(stream, 1, &keyboard("Mouse", &[])).await,
                1 => write(stream, 1, &keyboard("HyperX", leds)).await,
                1100 => assert_eq!(device, 1),
                1050 => return body,
                other => panic!("unexpected {other}"),
            }
        }
    }

    #[tokio::test]
    async fn lights_keys_and_restores_them_after_a_reconnect() {
        LocalSet::new()
            .run_until(async {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let mut service = RgbService::default();
                service.setup(Some(RgbConfig {
                    device_name: "HyperX".into(),
                    client_name: "RPC".into(),
                    on_led: [1, 2, 3],
                    off_led: [0, 0, 9],
                    error_led: [255, 0, 0],
                    server_addr: "127.0.0.1".into(),
                    server_port: listener.local_addr().unwrap().port(),
                    key_map_fn: Rc::new(|led| Ok(led.to_lowercase())),
                }));
                let (mut stream, _) = listener.accept().await.unwrap();
                let all = handshake(&mut stream, &["F1", "F2"]).await;
                assert_eq!(all, [14, 0, 0, 0, 2, 0, 0, 0, 9, 0, 0, 0, 9, 0]);

                service.update_color("nope", KeyState::On);
                service.update_color("f2", KeyState::On);
                assert_eq!(read(&mut stream).await, (1, 1052, vec![1, 0, 0, 0, 1, 2, 3, 0]));

                // another order, as after an update of OpenRGB
                write(&mut stream, 100, &[]).await;
                let all = handshake(&mut stream, &["F2", "F1"]).await;
                assert_eq!(all[6..], [1, 2, 3, 0, 0, 0, 9, 0]);

                drop(stream);
                tokio::task::yield_now().await;
                service.update_color("f1", KeyState::Error);
                let (mut stream, _) = listener.accept().await.unwrap();
                let all = handshake(&mut stream, &["F1", "F2"]).await;
                assert_eq!(all[6..], [255, 0, 0, 0, 1, 2, 3, 0]);
                service.teardown();
            })
            .await;
    }
}
