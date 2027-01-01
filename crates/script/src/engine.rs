use client::color::green;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use client::{ClientService, HttpAgent, HttpClient};
use mlua::{HookTriggers, Lua, Table, VmState};
use tracing::{debug, error, info};

use crate::api::{Api, message};
use crate::keys::Hotkey;
use crate::lock::Locks;
use crate::prompt::{PromptService, PromptUi};
use crate::run::Run;
use crate::settings::{HubConfig, LogLevel, RgbConfig};
use crate::shortcut::{Shortcut, ShortcutProcessing};
use crate::variables::{Variables, to_lua};
use crate::{app, flow, info, prompt, remote, setup};

/// Major versions of http-remote-pc-control, PCs with others are refused. 4 has the same API as 3.
const SUPPORTED_CLIENTS: [&str; 2] = ["3", "4"];
/// A script that doesn't call any API for this long is stuck in a loop and freezes the app.
const STUCK_AFTER: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    On,
    Off,
    Error,
}

/// What a script needs from this PC. The app connects it to `native` and `rgb`.
pub trait Host {
    fn register_hotkey(&self, key: &str, modifiers: &[String]) -> Result<u32>;
    fn unregister_hotkey(&self, id: u32) -> Result<()>;
    fn set_window_title(&self, title: &str);
    fn set_log_level(&self, level: Option<LogLevel>);
    fn update_color(&self, key: &str, state: KeyState);
    fn configure_rgb(&self, rgb: Option<&RgbConfig>);
}

pub struct Paths {
    pub config: PathBuf,
    pub variables: PathBuf,
}

/// One loaded config. A reload creates a new one, running shortcuts keep the old one.
pub struct Engine {
    pub lua: Lua,
    /// Created by the first command, the settings can't change after that.
    pub client: OnceCell<ClientService>,
    pub agent: HttpAgent,
    path: PathBuf,
    pub locks: Rc<Locks>,
    pub prompts: Rc<PromptService>,
    pub shuffle_orders: RefCell<HashMap<String, bool>>,
    pub api_names: RefCell<BTreeSet<&'static str>>,
    script: Weak<Script>,
    pub settings: OnceCell<HubConfig>,
    pub shortcuts: RefCell<Vec<Rc<Shortcut>>>,
    pub loaded: Cell<bool>,
    last_progress: Rc<Cell<Instant>>,
    /// Line of the command that is starting now.
    pub place: RefCell<String>,
}

struct Registered {
    id: u32,
    shortcut: Rc<Shortcut>,
}

pub struct Script {
    me: Weak<Script>,
    host: Rc<dyn Host>,
    agent: HttpAgent,
    config: RefCell<PathBuf>,
    pub variables: Variables,
    locks: Rc<Locks>,
    prompts: Rc<PromptService>,
    processing: ShortcutProcessing,
    pub engine: RefCell<Option<Rc<Engine>>>,
    hotkeys: RefCell<BTreeMap<Hotkey, Registered>>,
}

/// Remembers when the script was last resumed, so the hook can find a stuck one.
pub async fn guarded<F: Future>(engine: &Engine, future: F) -> F::Output {
    let mut future = pin!(future);
    std::future::poll_fn(|cx| {
        engine.last_progress.set(Instant::now());
        future.as_mut().poll(cx)
    })
    .await
}

/// The PC has to answer, and its version has to fit.
pub async fn ping(client: &ClientService, pc: &str, timeout: Duration) -> Result<()> {
    let response = client.app.ping(pc, Some(timeout)).await?;
    let version = response.version.unwrap_or_else(|| "1.x.x".to_owned());
    if !version.split('.').next().is_some_and(|major| SUPPORTED_CLIENTS.contains(&major)) {
        let expected = SUPPORTED_CLIENTS.join(".x.x or ");
        bail!("Unsupported client version {version} on {pc}, expected {expected}.x.x");
    }
    Ok(())
}

impl Script {
    pub fn new(host: Rc<dyn Host>, agent: HttpAgent, ui: Arc<dyn PromptUi>, paths: Paths) -> Result<Rc<Self>> {
        let variables = Variables::load(paths.variables)?;
        Ok(Rc::new_cyclic(|me| Self {
            me: me.clone(),
            processing: ShortcutProcessing::new(host.clone()),
            host,
            agent,
            config: RefCell::new(paths.config),
            variables,
            locks: Rc::default(),
            prompts: Rc::new(PromptService::new(ui)),
            engine: RefCell::default(),
            hotkeys: RefCell::default(),
        }))
    }

    /// Loads the config and registers its shortcuts. If something fails, everything stays as it was.
    /// A config without shortcuts is a script: it only runs, and the current config stays.
    pub async fn reload_shortcuts(&self, config: Option<PathBuf>, variables: Option<PathBuf>) -> Result<()> {
        let config = config.unwrap_or_else(|| self.config.borrow().clone());
        let old_variables = self.variables.path();
        self.variables.reload(variables)?;
        match self.load(&config).await {
            Ok(engine) if self.is_script(&engine) => {
                info!("Finished {}, it has no shortcuts", green(file_name(&config)));
                self.restore_variables(old_variables)
            }
            Ok(engine) => {
                self.config.replace(config.clone());
                self.host.configure_rgb(engine.settings().rgb.as_ref());
                self.host.set_window_title(&engine.name());
                self.engine.replace(Some(engine));
                self.variables.remember_config(&config)
            }
            Err(e) => {
                self.restore_variables(old_variables)?;
                Err(e)
            }
        }
    }

    fn restore_variables(&self, old: PathBuf) -> Result<()> {
        if self.variables.path() == old { Ok(()) } else { self.variables.reload(Some(old)) }
    }

    /// The current config can lose all its shortcuts, that doesn't make it a script.
    fn is_script(&self, engine: &Engine) -> bool {
        let is_current = self.engine.borrow().is_some() && engine.path == *self.config.borrow();
        engine.shortcuts.borrow().is_empty() && !is_current
    }

    async fn load(&self, config: &Path) -> Result<Rc<Engine>> {
        let engine = Engine::load(self, config)?;
        engine.run(config).await?;
        self.host.set_log_level(engine.settings().log_level);
        let is_script = self.is_script(&engine);
        // a script that already talked to its PCs doesn't need it
        if !is_script || engine.client.get().is_none() {
            self.ping_clients(&engine).await?;
        }
        if is_script {
            return Ok(engine);
        }
        self.register_shortcuts(&engine)?;
        info!("Loaded config {} from {}", green(engine.name()), config.display());
        let mut shortcuts: Vec<_> =
            engine.shortcuts.borrow().iter().map(|s| format!("{}: {}", green(&s.keys), s.name)).collect();
        shortcuts.sort();
        shortcuts.iter().for_each(|s| info!("{s}"));
        Ok(engine)
    }

    async fn ping_clients(&self, engine: &Rc<Engine>) -> Result<()> {
        let mut pings = tokio::task::JoinSet::new();
        for pc in engine.settings().http.ips.keys() {
            let (engine, pc) = (engine.clone(), pc.clone());
            pings.spawn_local(async move { ping(engine.client(), &pc, engine.settings().http_request_init).await });
        }
        while let Some(ping) = pings.join_next().await {
            ping??;
        }
        Ok(())
    }

    /// A hotkey that is in both configs stays registered and only gets its new function.
    fn register_shortcuts(&self, engine: &Engine) -> Result<()> {
        let mut hotkeys = self.hotkeys.borrow_mut();
        let mut added = Vec::new();
        let shortcuts = engine.shortcuts.borrow();
        for shortcut in shortcuts.iter() {
            let hotkey = &shortcut.hotkey;
            if hotkeys.contains_key(hotkey) {
                continue;
            }
            match self.host.register_hotkey(&hotkey.key, &hotkey.modifiers) {
                Ok(id) => added.push((hotkey.clone(), Registered { id, shortcut: shortcut.clone() })),
                Err(e) => {
                    for (_, registered) in added {
                        self.unregister(registered.id);
                    }
                    return Err(e.context(format!("Unable to register {}", shortcut.keys)));
                }
            }
        }
        hotkeys.extend(added);
        let wanted: BTreeMap<_, _> = shortcuts.iter().map(|s| (&s.hotkey, s)).collect();
        hotkeys.retain(|hotkey, registered| {
            if let Some(shortcut) = wanted.get(hotkey) {
                registered.shortcut = (*shortcut).clone();
                true
            } else {
                self.unregister(registered.id);
                false
            }
        });
        Ok(())
    }

    fn unregister(&self, id: u32) {
        if let Err(e) = self.host.unregister_hotkey(id) {
            error!("{e:#}");
        }
    }

    /// A hotkey was pressed. Ends when its shortcut does.
    pub async fn on_hotkey(&self, id: u32) -> Result<()> {
        let shortcut = self.hotkeys.borrow().values().find(|r| r.id == id).map(|r| r.shortcut.clone());
        let engine = self.engine.borrow().clone();
        match (engine, shortcut) {
            (Some(engine), Some(shortcut)) => self.processing.run_shortcut(engine, shortcut).await,
            _ => Ok(()), // pressed while its config was being replaced
        }
    }

    /// Hotkeys as they are written in the config.
    pub fn shortcuts(&self) -> Vec<String> {
        self.hotkeys.borrow().values().map(|r| r.shortcut.keys.clone()).collect()
    }

    pub fn hotkey_id(&self, keys: &str) -> Option<u32> {
        let hotkey = Hotkey::parse(keys).ok()?;
        self.hotkeys.borrow().get(&hotkey).map(|r| r.id)
    }

    pub fn destroy(&self) {
        self.processing.stop_all();
        for (_, registered) in std::mem::take(&mut *self.hotkeys.borrow_mut()) {
            self.unregister(registered.id);
        }
    }

    /// Asks which of the configs that were loaded before to load.
    pub async fn prompt_config(&self, message: Option<String>) -> Result<PathBuf> {
        let paths = self.variables.config_paths();
        if paths.is_empty() {
            bail!("no config was loaded before");
        }
        let names: Vec<_> = paths.iter().map(|p| file_name(p)).collect();
        let message = message.filter(|m| !m.is_empty()).unwrap_or_else(|| "Select config file".to_owned());
        let selected = self.prompts.select(message, &names).await?;
        Ok(paths[selected].clone())
    }

    pub fn config_paths(&self) -> Vec<PathBuf> {
        self.variables.config_paths()
    }
}

impl Engine {
    fn load(script: &Script, path: &Path) -> Result<Rc<Self>> {
        debug!("Loading config from {}", path.display());
        let lua = Lua::new();
        if let Some(dir) = path.parent() {
            let package: Table = lua.globals().get("package")?;
            package.set("path", format!("{}/?.lua", dir.display()))?;
        }
        let engine = Rc::new(Self {
            client: OnceCell::new(),
            agent: script.agent.clone(),
            path: path.to_owned(),
            locks: script.locks.clone(),
            prompts: script.prompts.clone(),
            shuffle_orders: RefCell::default(),
            api_names: RefCell::default(),
            script: script.me.clone(),
            settings: OnceCell::new(),
            shortcuts: RefCell::default(),
            loaded: Cell::new(false),
            last_progress: Rc::new(Cell::new(Instant::now())),
            place: RefCell::default(),
            lua,
        });
        engine.stop_endless_loops()?;
        // the API goes last, so an old variable can't replace a function
        for (name, value) in script.variables.all() {
            engine.set_global(&name, &value)?;
        }
        let api = Api { lua: &engine.lua, ctx: &engine };
        setup::register(&api)?;
        flow::register(&api)?;
        remote::register(&api)?;
        info::register(&api)?;
        prompt::register(&api)?;
        app::register(&api)?;
        Ok(engine)
    }

    /// Runs the file itself. Commands outside of shortcuts are executed here.
    async fn run(&self, path: &Path) -> Result<()> {
        let text = std::fs::read(path).with_context(|| format!("Unable to open config {}", path.display()))?;
        let chunk = self.lua.load(text).set_name(format!("@{}", file_name(path)));
        let run = Run::new("script");
        let result = run.clone().scope(guarded(self, chunk.exec_async())).await;
        let mut tasks = run.tasks.take();
        tasks.shutdown().await;
        self.loaded.set(true);
        result.map_err(|e| anyhow!(message(&e)))
    }

    pub fn resolve(&self, path: Option<String>) -> Option<PathBuf> {
        let path = path.filter(|p| !p.is_empty())?;
        Some(self.path.parent().map_or_else(|| PathBuf::from(&path), |dir| dir.join(&path)))
    }

    fn stop_endless_loops(&self) -> Result<()> {
        let progress = self.last_progress.clone();
        self.lua.set_global_hook(HookTriggers::new().every_nth_instruction(100_000), move |_, _| {
            if progress.get().elapsed() > STUCK_AFTER {
                return Err(mlua::Error::runtime("the script is stuck in a loop without delay or any other command"));
            }
            Ok(VmState::Continue)
        })?;
        Ok(())
    }

    pub fn client(&self) -> &ClientService {
        self.client
            .get_or_init(|| ClientService::new(HttpClient::new(self.agent.clone(), self.settings().http.clone())))
    }

    /// Default ones if the config didn't call `config{}` until now.
    fn settings(&self) -> &HubConfig {
        self.settings.get_or_init(HubConfig::default)
    }

    pub fn reloads_itself(&self) -> bool {
        self.settings().auto_reload
    }

    /// The config and what it loaded with `require`. Modules of Lua itself are here too, as files that don't exist.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files = vec![self.path.clone()];
        let loaded = self.lua.globals().get::<Table>("package").and_then(|package| package.get::<Table>("loaded"));
        if let (Ok(loaded), Some(dir)) = (loaded, self.path.parent()) {
            let names = loaded.pairs::<String, mlua::Value>().filter_map(|pair| Some(pair.ok()?.0));
            files.extend(names.map(|name| dir.join(name.replace('.', "/") + ".lua")));
        }
        files
    }

    fn name(&self) -> String {
        self.settings().name.clone().unwrap_or_else(|| "Hotkey-hub".to_owned())
    }

    pub fn script(&self) -> Result<Rc<Script>> {
        self.script.upgrade().context("the app is closing")
    }

    pub fn set_global(&self, name: &str, value: &serde_json::Value) -> Result<()> {
        Ok(self.lua.globals().set(name, to_lua(&self.lua, value)?)?)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
