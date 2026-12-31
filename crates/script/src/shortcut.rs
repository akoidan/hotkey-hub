use client::color::green;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use anyhow::{Result, anyhow};
use mlua::Function;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info};

use crate::api::message;
use crate::engine::{Engine, Host, KeyState, guarded};
use crate::keys::Hotkey;
use crate::run::Run;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Behaviour {
    #[default]
    Stacking,
    Pausable,
    Restart,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ShortcutOpts {
    /// What to do when it's pressed again while still running.
    /// "stacking" (default): run one more. "pausable": stop it. "restart": stop it and start again
    pub behaviour: Option<Behaviour>,
    /// Shortcuts with the same group stop / restart each other. Only for "pausable" and "restart"
    pub group_with: Option<String>,
}

pub struct Shortcut {
    /// As it's written in the config.
    pub keys: String,
    pub hotkey: Hotkey,
    pub name: String,
    pub function: Function,
    pub behaviour: Behaviour,
    pub group: String,
}

#[derive(PartialEq)]
enum Status {
    Running,
    Terminating,
}

struct Iteration {
    id: Rc<str>,
    hotkey: Hotkey,
    status: Status,
    stop: CancellationToken,
}

/// Starts, pauses and restarts shortcuts.
pub struct ShortcutProcessing {
    in_progress: RefCell<HashMap<String, Vec<Iteration>>>,
    host: Rc<dyn Host>,
}

impl ShortcutProcessing {
    pub fn new(host: Rc<dyn Host>) -> Self {
        Self { in_progress: RefCell::default(), host }
    }

    /// Ends when the shortcut does. Failing is logged here.
    pub async fn run_shortcut(&self, engine: Rc<Engine>, shortcut: Rc<Shortcut>) -> Result<()> {
        let key = shortcut.keys.rsplit('+').next().unwrap_or_default();
        let run = Run::new(key);
        run.clone()
            .scope(async {
                self.host.update_color(&shortcut.hotkey.key, KeyState::On);
                let result =
                    if self.may_start(&shortcut) { self.execute(&engine, &shortcut, &run).await } else { Ok(()) };
                let running = self.in_progress.borrow();
                let still_running =
                    running.get(&shortcut.group).is_some_and(|all| all.iter().any(|i| i.hotkey == shortcut.hotkey));
                if let Err(e) = &result {
                    error!("{e:#}");
                    self.host.update_color(&shortcut.hotkey.key, KeyState::Error);
                } else if !still_running {
                    self.host.update_color(&shortcut.hotkey.key, KeyState::Off);
                }
                result
            })
            .await
    }

    pub fn stop_all(&self) {
        self.in_progress.borrow().values().flatten().for_each(|iteration| iteration.stop.cancel());
    }

    /// Applies the behaviour: a pausable shortcut that is running is stopped instead of started.
    fn may_start(&self, shortcut: &Shortcut) -> bool {
        let mut in_progress = self.in_progress.borrow_mut();
        let group = in_progress.entry(shortcut.group.clone()).or_default();
        let running = group.iter().any(|i| i.status == Status::Running);
        let terminating = group.iter().any(|i| i.status == Status::Terminating);
        match shortcut.behaviour {
            Behaviour::Pausable if terminating => {
                info!(
                    "{} pressed. Waiting for the previous {} to finish",
                    green(&shortcut.keys),
                    green(&shortcut.name)
                );
                return false;
            }
            Behaviour::Stacking => return true,
            Behaviour::Pausable | Behaviour::Restart => {}
        }
        for iteration in group.iter_mut().filter(|i| i.status == Status::Running) {
            debug!("Stopping {}", iteration.id);
            iteration.status = Status::Terminating;
            iteration.stop.cancel();
        }
        shortcut.behaviour == Behaviour::Restart || !running
    }

    async fn execute(&self, engine: &Rc<Engine>, shortcut: &Shortcut, run: &Rc<Run>) -> Result<()> {
        let stop = CancellationToken::new();
        self.in_progress.borrow_mut().entry(shortcut.group.clone()).or_default().push(Iteration {
            id: run.id.clone(),
            hotkey: shortcut.hotkey.clone(),
            status: Status::Running,
            stop: stop.clone(),
        });
        let _registration = Registration { processing: self, group: &shortcut.group, id: &run.id };
        info!("{} pressed. Running {}", green(&shortcut.keys), green(&shortcut.name));
        // stopping drops the script where it waits, so nothing in it can catch that
        let result = tokio::select! {
            biased;
            () = stop.cancelled() => {
                info!("{} pressed. Stopped {}", green(&shortcut.keys), green(&shortcut.name));
                Ok(())
            }
            result = guarded(engine, shortcut.function.call_async::<()>(())) => result,
        };
        let mut tasks = run.tasks.take();
        tasks.shutdown().await;
        result.map_err(|e| anyhow!(message(&e)))
    }
}

struct Registration<'a> {
    processing: &'a ShortcutProcessing,
    group: &'a str,
    id: &'a Rc<str>,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        let mut in_progress = self.processing.in_progress.borrow_mut();
        if let Some(group) = in_progress.get_mut(self.group) {
            group.retain(|iteration| !Rc::ptr_eq(&iteration.id, self.id));
        }
    }
}
