use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum LogLevel {
    Fatal,
    Error,
    Warn,
    Log,
    Debug,
    Verbose,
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
    /// Set to debug to print more info
    #[arg(long, value_enum, default_value = "log")]
    pub log_level: LogLevel,
    /// Runs an http server on localhost that allows to reload the config or variables
    #[arg(long)]
    pub api_server: bool,
    /// Port of the api server
    #[arg(long, default_value_t = 6000)]
    pub api_port: u16,
    /// Directory that contains key.pem, cert.pem, ca-cert.pem for MTLS [default: certs in the config folder]
    #[arg(long)]
    pub cert_dir: Option<PathBuf>,
}

/// %APPDATA%/hotkey-hub or ~/.config/hotkey-hub
pub fn config_dir() -> Result<PathBuf> {
    let variable = if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" };
    let dir = match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().context("There is no home directory")?.join(".config"),
    };
    Ok(dir.join("hotkey-hub"))
}
