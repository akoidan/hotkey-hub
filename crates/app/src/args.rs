use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use script::{LogLevel, Paths};

fn log_level() -> impl TypedValueParser<Value = LogLevel> {
    PossibleValuesParser::new(LogLevel::NAMES).try_map(|name| name.parse::<LogLevel>())
}

/// Allows to control remote pc using OS hotkeys
#[derive(Clone, Debug, Parser)]
#[command(
    name = "hotkey-hub",
    version,
    after_help = "Refer to https://github.com/akoidan/hotkey-hub for more documentation"
)]
pub struct Args {
    /// Lua config that describes hotkeys [default: config.lua in the config folder]
    #[arg(long)]
    pub config_file: Option<PathBuf>,
    /// File that keeps saved variables across restarts [default: variables.json in the config folder]
    #[arg(long)]
    pub variables_file: Option<PathBuf>,
    /// Overrides logLevel of the config. Set to debug to print more info
    #[arg(long, value_parser = log_level())]
    pub log_level: Option<LogLevel>,
    /// Folder with private.key, the public keys of paired PCs (pcs), config.lua and variables.json
    /// [default: hotkey-hub in %APPDATA% or ~/.config]
    #[arg(long)]
    pub config_dir: Option<PathBuf>,
    /// Pairs with a PC and exits. The ID is in the title of http-remote-pc-control, an address works in the same network
    #[arg(long, value_name = "ID or address")]
    pub pair: Option<String>,
}

impl Args {
    pub fn config_dir(&self) -> Result<PathBuf> {
        match &self.config_dir {
            Some(dir) => absolute(dir),
            None => default_config_dir(),
        }
    }

    pub fn paths(&self) -> Result<Paths> {
        let dir = self.config_dir()?;
        let path = |given: &Option<PathBuf>, default: &str| given.as_deref().map_or(Ok(dir.join(default)), absolute);
        Ok(Paths {
            config: path(&self.config_file, "config.lua")?,
            variables: path(&self.variables_file, "variables.json")?,
        })
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).with_context(|| format!("Wrong path {}", path.display()))
}

/// %APPDATA%/hotkey-hub or ~/.config/hotkey-hub
fn default_config_dir() -> Result<PathBuf> {
    let variable = if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" };
    let dir = match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().context("There is no home directory")?.join(".config"),
    };
    Ok(dir.join("hotkey-hub"))
}
