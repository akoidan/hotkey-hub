//! The few messages of the OpenRGB SDK we need.
//!
//! Always speaks version 3, so devices of old and new OpenRGB versions are read by the same code.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc;

const PROTOCOL: u32 = 3;
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: u32 = 16 * 1024 * 1024;

const CONTROLLER_COUNT: u32 = 0;
const CONTROLLER_DATA: u32 = 1;
const PROTOCOL_VERSION: u32 = 40;
const CLIENT_NAME: u32 = 50;
const DEVICE_LIST_UPDATED: u32 = 100;
const UPDATE_LEDS: u32 = 1050;
const UPDATE_SINGLE_LED: u32 = 1052;
const SET_CUSTOM_MODE: u32 = 1100;

/// Red, green, blue.
pub type Color = [u8; 3];

#[derive(Debug, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub leds: Vec<String>,
}

struct Packet {
    command: u32,
    body: Vec<u8>,
}

pub struct Client {
    writer: OwnedWriteHalf,
    packets: mpsc::Receiver<Packet>,
    protocol: u32,
}

impl Client {
    pub async fn connect(address: &str, port: u16, name: &str) -> Result<Self> {
        let stream = tokio::time::timeout(TIMEOUT, TcpStream::connect((address, port)))
            .await
            .context("Connection timed out")??;
        stream.set_nodelay(true)?;
        let (reader, writer) = stream.into_split();
        let (sender, packets) = mpsc::channel(16);
        tokio::spawn(read_packets(reader, sender));
        let mut client = Self { writer, packets, protocol: PROTOCOL };
        client.send(0, PROTOCOL_VERSION, &PROTOCOL.to_le_bytes()).await?;
        let version = client.receive(PROTOCOL_VERSION).await?;
        client.protocol = Reader::new(&version).u32()?.min(PROTOCOL);
        client.send(0, CLIENT_NAME, &[name.as_bytes(), &[0]].concat()).await?;
        Ok(client)
    }

    pub async fn devices(&mut self) -> Result<Vec<Device>> {
        self.send(0, CONTROLLER_COUNT, &[]).await?;
        let count = self.receive(CONTROLLER_COUNT).await?;
        let mut devices = Vec::new();
        for id in 0..Reader::new(&count).u32()? {
            self.send(id, CONTROLLER_DATA, &self.protocol.to_le_bytes()).await?;
            let body = self.receive(CONTROLLER_DATA).await?;
            devices.push(parse_device(id, &body, self.protocol).with_context(|| format!("device {id}"))?);
        }
        Ok(devices)
    }

    pub async fn set_custom_mode(&mut self, device: u32) -> Result<()> {
        self.send(device, SET_CUSTOM_MODE, &[]).await
    }

    pub async fn update_all_leds(&mut self, device: u32, colors: &[Color]) -> Result<()> {
        let size = u32::try_from(4 + 2 + colors.len() * 4)?;
        let mut body = size.to_le_bytes().to_vec();
        body.extend(u16::try_from(colors.len())?.to_le_bytes());
        for [r, g, b] in colors {
            body.extend([*r, *g, *b, 0]);
        }
        self.send(device, UPDATE_LEDS, &body).await
    }

    pub async fn update_single_led(&mut self, device: u32, led: u32, [r, g, b]: Color) -> Result<()> {
        let mut body = led.to_le_bytes().to_vec();
        body.extend([r, g, b, 0]);
        self.send(device, UPDATE_SINGLE_LED, &body).await
    }

    /// Ends when the devices have to be read again. Fails when the connection is lost.
    pub async fn wait_for_changes(&mut self) -> Result<()> {
        while let Some(packet) = self.packets.recv().await {
            if packet.command == DEVICE_LIST_UPDATED {
                return Ok(());
            }
        }
        bail!("OpenRGB closed the connection")
    }

    async fn send(&mut self, device: u32, command: u32, body: &[u8]) -> Result<()> {
        let size = u32::try_from(body.len())?;
        let mut packet = b"ORGB".to_vec();
        for number in [device, command, size] {
            packet.extend(number.to_le_bytes());
        }
        packet.extend(body);
        Ok(self.writer.write_all(&packet).await?)
    }

    async fn receive(&mut self, command: u32) -> Result<Vec<u8>> {
        let answer = async {
            while let Some(packet) = self.packets.recv().await {
                if packet.command == command {
                    return Ok(packet.body);
                }
            }
            bail!("OpenRGB closed the connection")
        };
        tokio::time::timeout(TIMEOUT, answer).await.context("OpenRGB doesn't answer")?
    }
}

/// On its own task, because a packet that is read halfway can't be continued after a cancelled read.
async fn read_packets(mut reader: OwnedReadHalf, packets: mpsc::Sender<Packet>) -> Result<()> {
    loop {
        let mut header = [0; 16];
        tokio::select! {
            read = reader.read_exact(&mut header) => read?,
            () = packets.closed() => return Ok(()),
        };
        let mut header = Reader::new(&header);
        if header.take(4)? != b"ORGB" {
            bail!("not an OpenRGB server");
        }
        let (_device, command, size) = (header.u32()?, header.u32()?, header.u32()?);
        if size > MAX_BODY {
            bail!("packet of {size} bytes is too big");
        }
        let mut body = vec![0; size as usize];
        reader.read_exact(&mut body).await?;
        packets.send(Packet { command, body }).await?;
    }
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { rest: data }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(count).context("the message is cut off")?;
        self.rest = rest;
        Ok(taken)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    /// The length includes the zero at the end.
    fn string(&mut self) -> Result<String> {
        let length = self.u16()?;
        let bytes = self.take(length.into())?;
        Ok(String::from_utf8_lossy(bytes.strip_suffix(&[0]).unwrap_or(bytes)).into_owned())
    }
}

fn parse_device(id: u32, body: &[u8], protocol: u32) -> Result<Device> {
    let mut r = Reader::new(body);
    r.take(4 + 4)?; // size, type
    let name = r.string()?;
    let texts = if protocol >= 1 { 5 } else { 4 }; // vendor, description, version, serial, location
    for _ in 0..texts {
        r.string()?;
    }
    let modes = r.u16()?;
    r.take(4)?; // active mode
    for _ in 0..modes {
        r.string()?;
        // value, flags, speed min and max, brightness min and max, colors min and max, speed, brightness, direction,
        // color mode
        r.take(if protocol >= 3 { 12 * 4 } else { 9 * 4 })?;
        let colors = r.u16()?;
        r.take(usize::from(colors) * 4)?;
    }
    for _ in 0..r.u16()? {
        r.string()?;
        r.take(4 * 4)?; // type, leds min, max and count
        let matrix = r.u16()?;
        r.take(matrix.into())?;
    }
    let mut leds = Vec::new();
    for _ in 0..r.u16()? {
        leds.push(r.string()?);
        r.take(4)?; // value
    }
    Ok(Device { id, name, leds })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn text(value: &str) -> Vec<u8> {
        let length = u16::try_from(value.len() + 1).unwrap();
        [&length.to_le_bytes(), value.as_bytes(), &[0]].concat()
    }

    /// A keyboard as OpenRGB sends it with protocol 3.
    pub fn keyboard(name: &str, leds: &[&str]) -> Vec<u8> {
        let mut body = vec![0; 8];
        for value in [name, "vendor", "description", "1.0", "serial", "location"] {
            body.extend(text(value));
        }
        body.extend([1, 0, 0, 0, 0, 0]);
        body.extend(text("Direct"));
        body.extend([0; 48]);
        body.extend([1, 0, 9, 9, 9, 0]);
        body.extend([1, 0]);
        body.extend(text("Keyboard"));
        body.extend([0; 16]);
        body.extend([4, 0, 1, 2, 3, 4]);
        body.extend(u16::try_from(leds.len()).unwrap().to_le_bytes());
        for led in leds {
            body.extend(text(led));
            body.extend([0; 4]);
        }
        body
    }

    #[test]
    fn parses_a_device() {
        let device = parse_device(7, &keyboard("HyperX", &["Key: A", "Key: F1"]), 3).unwrap();
        assert_eq!(device, Device { id: 7, name: "HyperX".into(), leds: vec!["Key: A".into(), "Key: F1".into()] });
    }

    #[test]
    fn a_cut_off_device_is_an_error() {
        let body = keyboard("HyperX", &["Key: A"]);
        for length in 0..body.len() - 4 {
            assert!(parse_device(0, &body[..length], 3).is_err(), "{length}");
        }
    }
}
