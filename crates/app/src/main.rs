mod args;
mod host;
mod logger;

use std::io::IsTerminal;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use client::HttpAgent;
use client::color::green;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use script::{PromptService, Script, TerminalUi};
use tokio::sync::mpsc;
use tokio::task::LocalSet;
use tracing::{error, info};

use crate::args::Args;
use crate::host::LocalPc;

/// Made by build.rs.
const LUA_TYPES: &str = include_str!(concat!(env!("OUT_DIR"), "/hotkey-hub.d.lua"));

fn main() {
    let args = Args::parse();
    // turns on the colors in the old Windows console
    #[cfg(windows)]
    crossterm::ansi_support::supports_ansi();
    logger::init(args.log_level.unwrap_or_default());
    // reqwest is built without a default one
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    // Lua and all shortcuts live on this thread, like in Node
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    let code = LocalSet::new().block_on(&runtime, run(args));
    // don't wait for a prompt that is still reading the keyboard
    runtime.shutdown_timeout(Duration::from_millis(200));
    std::process::exit(code);
}

async fn run(args: Args) -> i32 {
    loop {
        let Err(e) = start_app(&args).await else { return 0 };
        error!("{e:#}");
        if !cfg!(windows) || !std::io::stdin().is_terminal() {
            return 1;
        }
        // the window would close before anybody can read the error
        info!("Press R to reload or Q to exit...");
        match tokio::task::spawn_blocking(wants_reload).await {
            Ok(Ok(true)) => {}
            _ => return 1,
        }
    }
}

fn wants_reload() -> std::io::Result<bool> {
    crossterm::terminal::enable_raw_mode()?;
    let answer = loop {
        let Event::Key(key) = crossterm::event::read()? else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break false,
            KeyCode::Char('r' | 'R') => break true,
            KeyCode::Char('q' | 'Q') => break false,
            _ => {}
        }
    };
    crossterm::terminal::disable_raw_mode()?;
    Ok(answer)
}

/// Runs until Ctrl+C, or until the end of a config without shortcuts.
async fn start_app(args: &Args) -> Result<()> {
    info!("Started hotkey-hub {}", green(env!("CARGO_PKG_VERSION")));
    let agent = HttpAgent::new(&args.config_dir()?)?;
    let fingerprint = agent.public_key()?.fingerprint();
    info!("The fingerprint of this PC is {}", green(&fingerprint));
    if let Some(to) = &args.pair {
        return script::pair(&agent, &PromptService::new(Arc::new(TerminalUi)), to, script::DEFAULT_PORT).await;
    }
    let paths = args.paths()?;
    let prompts = PromptService::new(Arc::new(TerminalUi));
    // a wrong --config-file is a mistake
    if args.config_file.is_none() && !paths.config.exists() && prompts.can_ask() {
        script::create_config(&prompts, &agent, &paths.config, LUA_TYPES).await?;
    } else {
        script::update_types(&paths.config, LUA_TYPES);
    }
    let (pressed, mut presses) = mpsc::unbounded_channel();
    let pc = Rc::new(LocalPc::new(pressed, fingerprint, args.log_level)?);
    let script = Script::new(pc.clone(), agent, Arc::new(TerminalUi), paths)?;
    let result = async {
        choose_config(args, &script).await?;
        if script.shortcuts().is_empty() {
            return Ok(()); // it was a script, and it's done
        }
        info!("App has successfully started with following shortcuts: {}", green(script.shortcuts().join(" ")));
        let mut stop = std::pin::pin!(stop_signal());
        let mut watch = std::pin::pin!(script.watch());
        loop {
            tokio::select! {
                () = &mut watch => {}
                stopped = &mut stop => return stopped,
                Some(id) = presses.recv() => {
                    let script = script.clone();
                    tokio::task::spawn_local(async move { script.on_hotkey(id).await });
                }
            }
        }
    }
    .await;
    script.destroy();
    pc.teardown();
    native::set_window_title("Hotkey-hub");
    result
}

/// Without --config-file asks which one of the configs that were loaded before to load.
async fn choose_config(args: &Args, script: &Script) -> Result<()> {
    let several = script.config_paths().len() > 1;
    let config = if args.config_file.is_none() && several { Some(script.prompt_config(None).await?) } else { None };
    script.reload_shortcuts(config, None).await
}

#[cfg(windows)]
async fn stop_signal() -> Result<()> {
    Ok(tokio::signal::ctrl_c().await?)
}

/// systemd stops services with SIGTERM.
#[cfg(unix)]
async fn stop_signal() -> Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result?,
        _ = terminate.recv() => {}
    }
    Ok(())
}
