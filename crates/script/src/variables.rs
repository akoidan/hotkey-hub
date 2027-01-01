use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mlua::serde::SerializeOptions;
use mlua::{Lua, LuaSerdeExt, Table, Value};
use serde::Serialize;
use serde_json::{Map, Number, Value as Json};
use tracing::warn;

const CONFIG_PATH: &str = "configPath";

/// variables.json: what `persistVariable` saved.
pub struct Variables {
    path: RefCell<PathBuf>,
    values: RefCell<Map<String, Json>>,
}

impl Variables {
    pub fn load(path: PathBuf) -> Result<Self> {
        warn_if_missing(&path);
        let values = read(&path)?;
        Ok(Self { path: RefCell::new(path), values: RefCell::new(values) })
    }

    /// Switches to another file, or reads the current one again.
    pub fn reload(&self, path: Option<PathBuf>) -> Result<()> {
        let path = path.unwrap_or_else(|| self.path.borrow().clone());
        if path != *self.path.borrow() {
            warn_if_missing(&path);
        }
        let values = read(&path)?;
        self.path.replace(path);
        self.values.replace(values);
        Ok(())
    }

    pub fn path(&self) -> PathBuf {
        self.path.borrow().clone()
    }

    pub fn all(&self) -> Map<String, Json> {
        self.values.borrow().clone()
    }

    /// `None` removes the variable.
    pub fn set(&self, name: &str, value: Option<Json>) -> Result<()> {
        match value {
            Some(value) => self.values.borrow_mut().insert(name.to_owned(), value),
            None => self.values.borrow_mut().shift_remove(name),
        };
        self.save()
    }

    /// Configs that were loaded before, for `promptConfig`.
    pub fn config_paths(&self) -> Vec<PathBuf> {
        let values = self.values.borrow();
        let paths = values.get(CONFIG_PATH).and_then(Json::as_array);
        paths.into_iter().flatten().filter_map(Json::as_str).map(PathBuf::from).collect()
    }

    pub fn remember_config(&self, config: &Path) -> Result<()> {
        let mut paths = self.config_paths();
        if paths.iter().any(|p| p == config) {
            return Ok(());
        }
        paths.push(config.to_owned());
        let paths = paths.iter().map(|p| Json::from(p.to_string_lossy())).collect();
        self.set(CONFIG_PATH, Some(Json::Array(paths)))
    }

    /// Tiny file, so it's written right away: nothing is lost if the app is closed.
    fn save(&self) -> Result<()> {
        let path = self.path.borrow();
        let text = serde_json::to_string_pretty(&*self.values.borrow())?;
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, &*path))
            .with_context(|| format!("Unable to save variables to {}", path.display()))
    }
}

fn warn_if_missing(path: &Path) {
    if !path.exists() {
        warn!("There is no variables file {}, it will be created", path.display());
    }
}

fn read(path: &Path) -> Result<Map<String, Json>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(path).with_context(|| format!("Unable to read {}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("{} is not valid JSON, note that comments are not allowed", path.display()))
}

/// Answers of a PC and saved variables. `null` becomes `nil`.
pub fn to_lua<T: Serialize + ?Sized>(lua: &Lua, value: &T) -> mlua::Result<Value> {
    let options =
        SerializeOptions::new().set_array_metatable(false).serialize_none_to_null(false).serialize_unit_to_null(false);
    lua.to_value_with(value, options)
}

pub fn to_json(value: &Value) -> Result<Json> {
    convert(value, 0)
}

#[allow(clippy::cast_possible_truncation)]
fn convert(value: &Value, depth: usize) -> Result<Json> {
    if depth > 50 {
        bail!("the table is nested too deep, or contains itself");
    }
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(b) => Json::Bool(*b),
        Value::Integer(i) => Json::from(*i),
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => Json::from(*n as i64),
        Value::Number(n) => Json::Number(Number::from_f64(*n).context("infinity and NaN can't be saved")?),
        Value::String(s) => Json::String(s.to_str()?.to_owned()),
        Value::Table(table) => convert_table(table, depth)?,
        other => bail!("{} can't be saved, only strings, numbers, booleans and tables", other.type_name()),
    })
}

fn convert_table(table: &Table, depth: usize) -> Result<Json> {
    let mut entries = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        entries.push(pair?);
    }
    let length = table.raw_len();
    if length > 0 && length == entries.len() {
        let items = table.sequence_values::<Value>().map(|item| convert(&item?, depth + 1));
        return Ok(Json::Array(items.collect::<Result<_>>()?));
    }
    let mut map = Map::new();
    for (key, value) in entries {
        let key = match key {
            Value::String(s) => s.to_str()?.to_owned(),
            Value::Integer(i) => i.to_string(),
            other => bail!("a table with a {} as a key can't be saved", other.type_name()),
        };
        map.insert(key, convert(&value, depth + 1)?);
    }
    map.sort_keys(); // Lua has no order, don't shuffle the file on every save
    Ok(Json::Object(map))
}
