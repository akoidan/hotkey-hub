mod api;
mod args;
mod host;
mod logger;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use client::CertService;
use client::color::green;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use script::{Paths, Script, TerminalUi};
use tokio::sync::mpsc;
use tokio::task::LocalSet;
use tracing::{error, info};

use crate::api::ReloadRequest;
use crate::args::{Args, config_dir};
use crate::host::LocalPc;

fn main() {
    let args = Args::parse();
    // turns on the colors in the old Windows console
    #[cfg(windows)]
    crossterm::ansi_support::supports_ansi();
    logger::init(args.log_level);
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
    if api::is_port_open(args.api_port).await {
        if args.api_server {
            bail!("Hotkey is already running at port {}", args.api_port);
        }
        let request = ReloadRequest {
            config_file: args.config_file.as_ref().map(std::path::absolute).transpose()?,
            variables_file: args.variables_file.as_ref().map(std::path::absolute).transpose()?,
        };
        api::send_reload(args.api_port, &request).await?;
        info!("Applied new configuration to already running hotkey-hub at port {}", args.api_port);
        return Ok(());
    }

    info!("Started hotkey-hub {}", green(env!("CARGO_PKG_VERSION")));
    let (pressed, mut presses) = mpsc::unbounded_channel();
    let pc = Rc::new(LocalPc::new(pressed)?);
    let script = create_script(args, pc.clone())?;
    let result = async {
        choose_config(args, &script).await?;
        if script.shortcuts().is_empty() && !args.api_server {
            return Ok(()); // it was a script, and it's done
        }
        let (reloads, mut reload_requests) = mpsc::unbounded_channel();
        if args.api_server {
            info!("Starting hotkey-hub daemon api at port {}", args.api_port);
            api::serve(args.api_port, reloads.clone()).await?;
        }
        info!("App has successfully started with following shortcuts: {}", green(script.shortcuts().join(" ")));
        let mut stop = std::pin::pin!(stop_signal());
        loop {
            tokio::select! {
                stopped = &mut stop => return stopped,
                Some(id) = presses.recv() => {
                    let script = script.clone();
                    tokio::task::spawn_local(async move { script.on_hotkey(id).await });
                }
                Some((request, answer)) = reload_requests.recv() => {
                    let script = script.clone();
                    tokio::task::spawn_local(async move {
                        let result = script.reload_shortcuts(request.config_file, request.variables_file).await;
                        if let Err(e) = &result {
                            error!("{e:#}");
                        }
                        let _ = answer.send(result);
                    });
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

fn create_script(args: &Args, pc: Rc<LocalPc>) -> Result<Rc<Script>> {
    let dir = config_dir()?;
    let path = |given: &Option<PathBuf>, default: &str| match given {
        Some(path) => std::path::absolute(path).with_context(|| format!("Wrong path {}", path.display())),
        None => Ok(dir.join(default)),
    };
    let agent = CertService::new(path(&args.cert_dir, "certs")?).http_agent()?;
    let paths = Paths {
        config: path(&args.config_file, "config.lua")?,
        variables: path(&args.variables_file, "variables.json")?,
    };
    Script::new(pc, agent, Arc::new(TerminalUi), paths)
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
