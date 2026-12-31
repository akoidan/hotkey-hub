mod key_names;

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use anyhow::{Context, Result, bail};
use tracing::error;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask, GrabMode, Keycode, ModMask, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use key_names::{keysym, modifier_mask};

/// X11 sees Caps Lock and Num Lock as modifiers, so every hotkey is grabbed with all combinations of them.
const LOCKS: [u16; 4] = [0, CAPS_LOCK, NUM_LOCK, CAPS_LOCK | NUM_LOCK];
const CAPS_LOCK: u16 = 1 << 1;
const NUM_LOCK: u16 = 1 << 4;

/// Key code and modifiers to the hotkey id.
type Registered = Arc<Mutex<BTreeMap<(Keycode, u16), u32>>>;

/// One X connection for all hotkeys. Keys are grabbed from the caller's thread, another thread waits for presses.
pub struct Hotkeys {
    connection: Arc<RustConnection>,
    root: Window,
    /// Invisible, only used to wake up the thread when it should stop.
    window: Window,
    thread: Option<JoinHandle<()>>,
    registered: Registered,
    next_id: u32,
}

impl Hotkeys {
    /// `on_press` runs on the hotkey thread.
    pub fn new(on_press: impl Fn(u32) + Send + 'static) -> Result<Self> {
        let (connection, screen) =
            x11rb::connect(None).context("Failed to open X display. Hotkeys need X11, Wayland doesn't allow them")?;
        let connection = Arc::new(connection);
        let root = connection.setup().roots[screen].root;
        let window = connection.generate_id()?;
        let aux = CreateWindowAux::new();
        connection.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &aux)?.check()?;
        let registered = Registered::default();
        let thread = std::thread::Builder::new().name("hotkeys".to_owned()).spawn({
            let (connection, registered) = (connection.clone(), registered.clone());
            move || {
                if let Err(e) = listen(&connection, window, &registered, &on_press) {
                    error!("Lost connection to the X server, hotkeys don't work any more: {e:#}");
                }
            }
        })?;
        Ok(Self { connection, root, window, thread: Some(thread), registered, next_id: 1 })
    }

    pub fn register_hotkey(&mut self, key: &str, modifiers: &[String]) -> Result<u32> {
        let symbol = keysym(key).with_context(|| format!("Key \"{key}\" can't be used in a hotkey on Linux"))?;
        let code = self.key_code(symbol)?.with_context(|| format!("This keyboard has no key \"{key}\""))?;
        let modifiers = modifiers.iter().try_fold(0, |all, name| {
            Ok::<_, anyhow::Error>(all | modifier_mask(name).with_context(|| format!("Unknown modifier \"{name}\""))?)
        })?;
        for locks in LOCKS {
            let grabbed = self
                .connection
                .grab_key(true, self.root, ModMask::from(modifiers | locks), code, GrabMode::ASYNC, GrabMode::ASYNC)?
                .check();
            if grabbed.is_err() {
                self.ungrab(code, modifiers)?;
                bail!("the hotkey is already used by another application");
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.registered.lock().unwrap_or_else(PoisonError::into_inner).insert((code, modifiers), id);
        Ok(id)
    }

    pub fn unregister_hotkey(&mut self, id: u32) -> Result<()> {
        let mut registered = self.registered.lock().unwrap_or_else(PoisonError::into_inner);
        let (code, modifiers) =
            *registered.iter().find(|(_, v)| **v == id).with_context(|| format!("Hotkey {id} not found"))?.0;
        registered.remove(&(code, modifiers));
        drop(registered);
        self.ungrab(code, modifiers)
    }

    pub fn cleanup_hotkeys(&mut self) {
        let all = std::mem::take(&mut *self.registered.lock().unwrap_or_else(PoisonError::into_inner));
        for (code, modifiers) in all.into_keys() {
            if let Err(e) = self.ungrab(code, modifiers) {
                error!("{e:#}");
            }
        }
    }

    fn ungrab(&self, code: Keycode, modifiers: u16) -> Result<()> {
        for locks in LOCKS {
            self.connection.ungrab_key(code, self.root, ModMask::from(modifiers | locks))?;
        }
        Ok(self.connection.flush()?)
    }

    fn key_code(&self, symbol: u32) -> Result<Option<Keycode>> {
        let setup = self.connection.setup();
        let count = setup.max_keycode - setup.min_keycode + 1;
        let mapping = self.connection.get_keyboard_mapping(setup.min_keycode, count)?.reply()?;
        let per_key = usize::from(mapping.keysyms_per_keycode).max(1);
        Ok((setup.min_keycode..=setup.max_keycode)
            .zip(mapping.keysyms.chunks(per_key))
            .find(|(_, symbols)| symbols.contains(&symbol))
            .map(|(code, _)| code))
    }

    fn stop(&self) -> Result<()> {
        let wake_up = ClientMessageEvent::new(32, self.window, x11rb::NONE, [0u32; 5]);
        self.connection.send_event(false, self.window, EventMask::NO_EVENT, wake_up)?.check()?;
        Ok(())
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.cleanup_hotkeys();
        if let (Ok(()), Some(thread)) = (self.stop(), self.thread.take()) {
            let _ = thread.join();
        }
    }
}

fn listen(connection: &RustConnection, window: Window, registered: &Registered, on_press: &impl Fn(u32)) -> Result<()> {
    loop {
        match connection.wait_for_event()? {
            Event::KeyPress(event) => {
                // the higher bits are mouse buttons
                let modifiers = u16::from(event.state) & 0xff & !(CAPS_LOCK | NUM_LOCK);
                let id =
                    registered.lock().unwrap_or_else(PoisonError::into_inner).get(&(event.detail, modifiers)).copied();
                if let Some(id) = id {
                    on_press(id);
                }
            }
            Event::ClientMessage(event) if event.window == window => return Ok(()),
            _ => {}
        }
    }
}

/// Terminals understand this escape sequence.
pub fn set_window_title(title: &str) {
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    let mut out = std::io::stdout();
    if std::io::IsTerminal::is_terminal(&out) {
        let _ = write!(out, "\x1b]0;{title}\x07").and_then(|()| out.flush());
    }
}
