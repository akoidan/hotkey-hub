//! App

use std::rc::Rc;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use mlua::{Function, Lua, Value, Variadic};
use serde::Serialize;
use tracing::info;

use crate::api::{Api, Ctx, Returned};
use crate::variables::to_json;

pub fn register(api: &Api) -> Result<()> {
    api.add_sync("persistVariable", persist_variable)?;
    api.add("reloadConfig", reload_config)?;
    api.add("reloadVariables", reload_variables)?;
    api.add("promptConfig", prompt_config)?;
    api.add_sync("now", now)?;
    api.add_value("platform", platform)?;
    api.add_sync("print", print)
}

/// Sets the global variable `name` and saves it to variables.json.
/// Saved variables are already set as globals when any config starts, so they survive restarts and config switches.
/// Other globals are lost on reload.
///
/// # Arguments
/// * `value: string | number | boolean | table | nil` - nil removes it
fn persist_variable(_: &Lua, ctx: Ctx, (name, value): (String, Value)) -> Result<()> {
    if ctx.api_names.borrow().contains(name.as_str()) {
        bail!("\"{name}\" is the name of a function");
    }
    let script = ctx.script()?;
    let json = to_json(&value).with_context(|| format!("\"{name}\""))?;
    ctx.lua.globals().set(name.as_str(), &value)?;
    // called by a shortcut of the previous config: the new one should see it too
    if let Some(current) = &*script.engine.borrow()
        && !Rc::ptr_eq(current, &ctx)
    {
        current.set_global(&name, &json)?;
    }
    script.variables.set(&name, (!value.is_nil()).then_some(json))
}

/// Loads another config. Without a path reloads the current one. A relative path starts at the current config.
/// The shortcut that called it finishes with the old config. A config without shortcuts only runs, the current one stays.
async fn reload_config(ctx: Ctx, path: Option<String>) -> Result<()> {
    let script = ctx.script()?;
    script.reload_shortcuts(ctx.resolve(path), None).await
}

/// Loads another variables file. Without a path reloads the current one.
async fn reload_variables(ctx: Ctx, path: Option<String>) -> Result<()> {
    let script = ctx.script()?;
    script.reload_shortcuts(None, ctx.resolve(path)).await
}

/// Shows the configs loaded before and loads the selected one.
///
/// # Arguments
/// * `message` - Default "Select config file"
async fn prompt_config(ctx: Ctx, message: Option<String>) -> Result<()> {
    let script = ctx.script()?;
    let selected = script.prompt_config(message).await?;
    script.reload_shortcuts(Some(selected), None).await
}

/// Current time in milliseconds.
fn now(_: &Lua, _: Ctx, (): ()) -> Result<i64> {
    Ok(i64::try_from(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis())?)
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Platform {
    Win32,
    Linux,
    Darwin,
}

/// OS of this PC, not of the remote one.
fn platform() -> Returned<Platform> {
    Returned(if cfg!(windows) {
        Platform::Win32
    } else if cfg!(target_os = "macos") {
        Platform::Darwin
    } else {
        Platform::Linux
    })
}

/// Writes to the log of the app.
fn print(lua: &Lua, _: Ctx, values: Variadic<Value>) -> Result<()> {
    let tostring: Function = lua.globals().get("tostring")?;
    let texts = values.into_iter().map(|v| tostring.call::<String>(v)).collect::<mlua::Result<Vec<_>>>()?;
    info!("{}", texts.join(" "));
    Ok(())
}
