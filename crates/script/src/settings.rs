use std::collections::BTreeMap;
use std::rc::Rc;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use client::HttpSettings;
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde::Deserialize;
use serde::de::IntoDeserializer;

use crate::api::Pc;

/// Of http-remote-pc-control.
pub const DEFAULT_PORT: u16 = 5525;

pub type KeyMapFn = Rc<dyn Fn(&str) -> Result<String>>;

/// Colors are red, green, blue.
#[derive(Clone)]
pub struct RgbConfig {
    pub device_name: String,
    pub client_name: String,
    pub on_led: [u8; 3],
    pub off_led: [u8; 3],
    pub error_led: [u8; 3],
    pub server_addr: String,
    pub server_port: u16,
    pub key_map_fn: KeyMapFn,
}

pub struct HubConfig {
    pub name: Option<String>,
    pub http: HttpSettings,
    pub http_request_init: Duration,
    pub log_level: Option<LogLevel>,
    pub auto_reload: bool,
    pub rgb: Option<RgbConfig>,
}

/// From few messages to many.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Fatal,
    Error,
    Warn,
    #[default]
    Log,
    Debug,
    Verbose,
}

impl LogLevel {
    pub const NAMES: [&str; 6] = ["fatal", "error", "warn", "log", "debug", "verbose"];
}

impl FromStr for LogLevel {
    type Err = serde::de::value::Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::deserialize(name.into_deserializer())
    }
}

#[derive(Default, Deserialize)]
#[serde(rename = "HubConfig", deny_unknown_fields, rename_all = "camelCase")]
struct RawConfig {
    /// PC name to its address ("192.168.1.2", "host.name" or "192.168.1.2:5001") or its ID ("K7QM-2XRD", works from
    /// other networks too). PCs that aren't paired yet are paired when the config loads. All of them are checked when the config loads
    ips: Option<BTreeMap<Pc, String>>,
    /// Name of this config in logs and in the window title
    name: Option<String>,
    /// How much this app logs, --log-level wins over it. Default "log"
    log_level: Option<LogLevel>,
    /// Loads the config again when its file is saved, or a file that it loads with `require`. Default true
    auto_reload: Option<bool>,
    /// Port of addresses without a port. Default 5525
    client_port: Option<u16>,
    /// Timeout of a request to a PC. Default 6000
    http_request: Option<u64>,
    /// Timeout of the first request that checks every PC. Default 3000
    http_request_init: Option<u64>,
    // has a function in it, so it's read separately
    #[serde(skip)]
    rgb: Option<RawRgb>,
}

/// Keyboard lights showing which shortcuts are running. Needs a running OpenRGB server
#[derive(Deserialize)]
#[serde(rename = "RgbConfig", deny_unknown_fields, rename_all = "camelCase")]
struct RawRgb {
    /// Name of the keyboard, see `openrgb --list-devices`
    device_name: String,
    /// Name of this app in OpenRGB. Default "RPC"
    client_name: Option<String>,
    /// Color while the shortcut is running. Default "#00FF00"
    on_led: Option<String>,
    /// Color while it's not running. Default "#000000"
    off_led: Option<String>,
    /// Color after it failed. Default "#FF0000"
    error_led: Option<String>,
    /// Default "localhost"
    server_addr: Option<String>,
    /// Default 6742
    server_port: Option<u16>,
    /// `fun(ledName: string): string` - Turns an OpenRGB key name into our `Key`. The default works for HyperX
    #[serde(skip)]
    key_map_fn: Option<Function>,
}

impl HubConfig {
    pub fn from_lua(lua: &Lua, table: &Table) -> Result<Self> {
        let mut raw: RawConfig = lua.from_value(Value::Table(copy_without(lua, table, "rgb")?))?;
        if let Some(rgb) = table.get::<Option<Table>>("rgb").context("rgb should be a table")? {
            raw.rgb = Some(RawRgb::from_lua(lua, &rgb).context("rgb")?);
        }
        for (name, address) in raw.ips.iter().flatten() {
            client::check_address(address).with_context(|| format!("ips.{name}"))?;
        }
        ensure!(raw.client_port != Some(0), "clientPort should be from 1 to 65535");
        let rgb = raw.rgb.take().map(rgb_config).transpose().context("rgb")?;
        Ok(Self::new(raw, rgb))
    }

    fn new(raw: RawConfig, rgb: Option<RgbConfig>) -> Self {
        Self {
            name: raw.name,
            http: HttpSettings {
                ips: raw.ips.unwrap_or_default(),
                client_port: raw.client_port.unwrap_or(DEFAULT_PORT),
                timeout: Duration::from_millis(raw.http_request.unwrap_or(6000)),
            },
            http_request_init: Duration::from_millis(raw.http_request_init.unwrap_or(3000)),
            log_level: raw.log_level,
            auto_reload: raw.auto_reload.unwrap_or(true),
            rgb,
        }
    }
}

impl Default for HubConfig {
    fn default() -> Self {
        Self::new(RawConfig::default(), None)
    }
}

fn copy_without(lua: &Lua, table: &Table, skipped: &str) -> Result<Table> {
    let copy = lua.create_table()?;
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        if key.as_string().is_none_or(|k| k != skipped) {
            copy.set(key, value)?;
        }
    }
    Ok(copy)
}

impl RawRgb {
    fn from_lua(lua: &Lua, table: &Table) -> Result<Self> {
        let mut raw: Self = lua.from_value(Value::Table(copy_without(lua, table, "keyMapFn")?))?;
        raw.key_map_fn = table.get("keyMapFn").context("keyMapFn should be a function")?;
        Ok(raw)
    }
}

fn rgb_config(raw: RawRgb) -> Result<RgbConfig> {
    let key_map_fn: KeyMapFn = match raw.key_map_fn {
        Some(function) => Rc::new(move |led| Ok(function.call::<String>(led)?)),
        None => Rc::new(|led| Ok(default_key_map(led))),
    };
    let color = |value: Option<String>, default: &str| parse_color(value.as_deref().unwrap_or(default));
    Ok(RgbConfig {
        device_name: raw.device_name,
        client_name: raw.client_name.unwrap_or_else(|| "RPC".to_owned()),
        on_led: color(raw.on_led, "#00FF00")?,
        off_led: color(raw.off_led, "#000000")?,
        error_led: color(raw.error_led, "#FF0000")?,
        server_addr: raw.server_addr.unwrap_or_else(|| "localhost".to_owned()),
        server_port: raw.server_port.unwrap_or(6742),
        key_map_fn,
    })
}

/// Works for HyperX: "Key: Page Up" is "page_up".
fn default_key_map(led: &str) -> String {
    let replacements = [(" arrow", ""), ("pause/break", "pause"), ("key: ", ""), (" (ansi)", ""), (" ", "_")];
    replacements.iter().fold(led.to_lowercase(), |name, (from, to)| name.replacen(from, to, 1))
}

fn parse_color(color: &str) -> Result<[u8; 3]> {
    let hex = color.strip_prefix('#').unwrap_or(color);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("Invalid color \"{color}\", it should look like \"#00FF00\"");
    }
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16);
    Ok([part(0)?, part(2)?, part(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#0A0bFF").unwrap(), [10, 11, 255]);
        assert_eq!(parse_color("FF0000").unwrap(), [255, 0, 0]);
        assert!(parse_color("#FF00").is_err());
        assert!(parse_color("#ééé").is_err());
    }

    #[test]
    fn led_names() {
        assert_eq!(default_key_map("Key: Page Up"), "page_up");
        assert_eq!(default_key_map("Key: Left Arrow"), "left");
        assert_eq!(default_key_map("Key: Pause/Break"), "pause");
        assert_eq!(default_key_map("Key: \\ (ANSI)"), "\\");
    }
}
