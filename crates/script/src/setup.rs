//! Setup: called while the config is loading

use std::rc::Rc;

use anyhow::{Result, anyhow, bail};
use mlua::{Function, Lua, Table};

use crate::api::{Api, Ctx, Opts, message};
use crate::keys::Hotkey;
use crate::pairing::pair_unknown;
use crate::settings::HubConfig;
use crate::shortcut::{Behaviour, Shortcut, ShortcutOpts};

pub fn register(api: &Api) -> Result<()> {
    api.add("config", config)?;
    api.add_sync("shortcut", shortcut)
}

/// Describes the PCs and the app settings. Can be left out if commands use addresses instead of PC names.
/// Goes before all commands, and only once.
///
/// # Arguments
/// * `settings: HubConfig`
async fn config(ctx: Ctx, settings: Table) -> Result<()> {
    if ctx.loaded.get() {
        bail!("can't be used inside a shortcut");
    }
    let settings = HubConfig::from_lua(&ctx.lua, &settings).map_err(|e| match e.downcast::<mlua::Error>() {
        Ok(e) => anyhow!(message(&e)),
        Err(e) => e,
    })?;
    if ctx.client.get().is_some() {
        bail!("should go before the first command");
    }
    ctx.settings.set(settings).map_err(|_| anyhow!("should be called only once"))?;
    // now, because the next line can already be a command
    if let Some(settings) = ctx.settings.get() {
        pair_unknown(&ctx.agent, &ctx.prompts, &settings.http, settings.http_request_init).await?;
    }
    Ok(())
}

/// Runs `func` when the keys are pressed on this PC.
/// Needs 1 to 3 modifiers and a key: "Alt+1", "Ctrl+Shift+F5". The same keys twice is an error.
///
/// # Arguments
/// * `name` - Shown in logs
fn shortcut(
    _: &Lua,
    ctx: Ctx,
    (keys, name, func, Opts(opts)): (String, String, Function, Opts<ShortcutOpts>),
) -> Result<()> {
    if ctx.loaded.get() {
        bail!("can't be used inside a shortcut");
    }
    let hotkey = Hotkey::parse(&keys)?;
    let behaviour = opts.behaviour.unwrap_or_default();
    if behaviour == Behaviour::Stacking && opts.group_with.is_some() {
        bail!("groupWith needs behaviour \"pausable\" or \"restart\"");
    }
    let mut shortcuts = ctx.shortcuts.borrow_mut();
    if let Some(same) = shortcuts.iter().find(|s| s.hotkey == hotkey) {
        bail!("{keys} is already used by \"{}\"", same.name);
    }
    let group = opts.group_with.unwrap_or_else(|| format!("{hotkey:?}"));
    shortcuts.push(Rc::new(Shortcut { keys, hotkey, name, function: func, behaviour, group }));
    Ok(())
}
