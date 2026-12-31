use std::fmt;

use anyhow::{Result, bail};
use mlua::{FromLua, Lua, LuaSerdeExt, Value};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// Keys that can be held in a shortcut.
pub const MODIFIERS: &[&str] = &[
    "control",
    "right_control",
    "alt",
    "right_alt",
    "shift",
    "right_shift",
    "meta",
    "right_meta",
    "win",
    "right_win",
    "cmd",
    "right_cmd",
    "fn",
];

/// Any key that can be pressed on a remote PC.
#[rustfmt::skip]
const KEYS: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w",
    "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14", "f15", "f16", "f17",
    "f18", "f19", "f20", "f21", "f22", "f23", "f24",
    "backspace", "delete", "return", "enter", "tab", "escape", "space", "insert", "print_screen", "home", "end",
    "page_up", "page_down", "up", "down", "left", "right", "caps_lock", "num_lock", "scroll_lock",
    "add", "subtract", "multiply", "divide", "clear", "numpad_0", "numpad_1", "numpad_2", "numpad_3", "numpad_4",
    "numpad_5", "numpad_6", "numpad_7", "numpad_8", "numpad_9", "numpad_decimal",
    ",", ".", "/", ";", "'", "[", "]", "\\", "-", "=", "`",
    "audio_mute", "audio_vol_down", "audio_vol_up", "audio_play", "audio_stop", "audio_pause", "audio_prev",
    "audio_next", "audio_rewind", "audio_forward", "audio_repeat", "audio_random",
    "lights_mon_up", "lights_mon_down", "lights_kbd_toggle", "lights_kbd_up", "lights_kbd_down", "menu", "pause",
];

pub fn is_key(name: &str) -> bool {
    KEYS.contains(&name) || MODIFIERS.contains(&name)
}

/// One key or a list of keys.
#[derive(Debug, Default)]
pub struct Keys(pub Vec<String>);

struct KeysVisitor;

impl<'de> Visitor<'de> for KeysVisitor {
    type Value = Keys;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key or a list of keys")
    }

    fn visit_str<E: de::Error>(self, key: &str) -> Result<Keys, E> {
        if is_key(key) { Ok(Keys(vec![key.to_owned()])) } else { Err(E::custom(format!("unknown key \"{key}\""))) }
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Keys, A::Error> {
        let mut keys = Vec::new();
        while let Some(key) = seq.next_element::<String>()? {
            keys.extend(self::KeysVisitor.visit_str::<A::Error>(&key)?.0);
        }
        Ok(Keys(keys))
    }

    /// `{}` in Lua can be both a list and an object.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
        match map.next_key::<String>()? {
            None => Ok(Keys::default()),
            Some(name) => Err(de::Error::custom(format!("expected a list of keys, got a field \"{name}\""))),
        }
    }
}

impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(KeysVisitor)
    }
}

impl FromLua for Keys {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        lua.from_value(value)
    }
}

/// `Shift+Alt+F1` is the same hotkey as `alt+shift+f1`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hotkey {
    pub modifiers: Vec<String>,
    pub key: String,
}

impl Hotkey {
    pub fn parse(text: &str) -> Result<Self> {
        let mut modifiers: Vec<String> = text
            .to_lowercase()
            .split('+')
            .map(|part| if part == "ctrl" { "control".to_owned() } else { part.to_owned() })
            .collect();
        let key = modifiers.pop().unwrap_or_default();
        if modifiers.is_empty() || modifiers.len() > 3 {
            bail!("Shortcut \"{text}\" needs 1 to 3 modifiers and a key, e.g. \"Alt+1\"");
        }
        if let Some(unknown) = modifiers.iter().find(|m| !MODIFIERS.contains(&m.as_str())) {
            bail!(
                "Shortcut \"{text}\" has an unknown modifier \"{unknown}\". Allowed are: ctrl, {}",
                MODIFIERS.join(", ")
            );
        }
        if !is_key(&key) {
            bail!("Shortcut \"{text}\" has an unknown key \"{key}\"");
        }
        modifiers.sort();
        let count = modifiers.len();
        modifiers.dedup();
        if modifiers.len() != count {
            bail!("Shortcut \"{text}\" has the same modifier twice");
        }
        Ok(Self { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use super::Hotkey;

    #[test]
    fn hotkeys() {
        let hotkey = Hotkey::parse("Shift+Ctrl+F5").unwrap();
        assert_eq!((hotkey.modifiers.join(" "), hotkey.key.as_str()), ("control shift".to_owned(), "f5"));
        assert_eq!(hotkey, Hotkey::parse("control+shift+f5").unwrap());
        for wrong in ["F5", "Alt+Alt+1", "Ctrl+Control+1", "Foo+1", "Alt+nope", "Alt+", "", "Alt+Shift+Ctrl+Win+1"] {
            assert!(Hotkey::parse(wrong).is_err(), "{wrong}");
        }
    }
}
