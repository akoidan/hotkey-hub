use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use client::HttpSettings;
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use serde::Deserialize;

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
    pub rgb: Option<RgbConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawConfig {
    ips: BTreeMap<String, String>,
    name: Option<String>,
    client_port: Option<u16>,
    http_request: Option<u64>,
    http_request_init: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawRgb {
    device_name: String,
    client_name: Option<String>,
    on_led: Option<String>,
    off_led: Option<String>,
    error_led: Option<String>,
    server_addr: Option<String>,
    server_port: Option<u16>,
}

impl HubConfig {
    pub fn from_lua(lua: &Lua, table: &Table) -> Result<Self> {
        // `rgb` has a function in it, so it's read separately
        let plain = copy_without(lua, table, "rgb")?;
        let raw: RawConfig = lua.from_value(Value::Table(plain))?;
        let rgb = match table.get::<Option<Table>>("rgb").context("rgb should be a table")? {
            Some(rgb) => Some(rgb_from_lua(lua, &rgb).context("rgb")?),
            None => None,
        };
        Ok(Self {
            name: raw.name,
            http: HttpSettings {
                ips: raw.ips,
                client_port: raw.client_port.unwrap_or(5000),
                timeout: Duration::from_millis(raw.http_request.unwrap_or(6000)),
            },
            http_request_init: Duration::from_millis(raw.http_request_init.unwrap_or(3000)),
            rgb,
        })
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

fn rgb_from_lua(lua: &Lua, table: &Table) -> Result<RgbConfig> {
    let raw: RawRgb = lua.from_value(Value::Table(copy_without(lua, table, "keyMapFn")?))?;
    let key_map_fn: KeyMapFn =
        match table.get::<Option<Function>>("keyMapFn").context("keyMapFn should be a function")? {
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
