use client::color::green;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use client::{ClientService, HttpAgent, HttpClient};
use mlua::{Function, HookTriggers, Lua, Table, Value, Variadic, VmState};
use tracing::{debug, error, info};

use crate::api::{Api, Ctx, Opts, message};
use crate::keys::Hotkey;
use crate::lock::Locks;
use crate::prompt::{PromptService, PromptUi};
use crate::settings::{HubConfig, RgbConfig};
use crate::shortcut::{Behaviour, Shortcut, ShortcutOpts, ShortcutProcessing};
use crate::variables::{Variables, to_json, to_lua};
use crate::{flow, info, prompt, remote};

/// PCs with another major version of http-remote-pc-control are refused.
const SUPPORTED_CLIENT: &str = "3";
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
    client: OnceCell<ClientService>,
    pub locks: Rc<Locks>,
    pub prompts: Rc<PromptService>,
    pub shuffle_orders: RefCell<HashMap<String, bool>>,
    pub api_names: RefCell<BTreeSet<&'static str>>,
    script: Weak<Script>,
    settings: OnceCell<HubConfig>,
    shortcuts: RefCell<Vec<Rc<Shortcut>>>,
    loaded: Cell<bool>,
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
    variables: Variables,
    locks: Rc<Locks>,
    prompts: Rc<PromptService>,
    processing: ShortcutProcessing,
    engine: RefCell<Option<Rc<Engine>>>,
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
    pub async fn reload_shortcuts(&self, config: Option<PathBuf>, variables: Option<PathBuf>) -> Result<()> {
        let config = config.unwrap_or_else(|| self.config.borrow().clone());
        let old_variables = self.variables.path();
        self.variables.reload(variables)?;
        match self.load(&config).await {
            Ok(engine) => {
                self.config.replace(config.clone());
                self.host.configure_rgb(engine.settings().rgb.as_ref());
                self.host.set_window_title(&engine.name());
                self.engine.replace(Some(engine));
                self.variables.remember_config(&config)
            }
            Err(e) => {
                if self.variables.path() != old_variables {
                    self.variables.reload(Some(old_variables))?;
                }
                Err(e)
            }
        }
    }

    async fn load(&self, config: &Path) -> Result<Rc<Engine>> {
        let engine = Engine::load(self, config)?;
        self.ping_clients(&engine).await?;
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
            pings.spawn_local(async move {
                let response = engine.client().app.ping(&pc, Some(engine.settings().http_request_init)).await?;
                let version = response.version.unwrap_or_else(|| "1.x.x".to_owned());
                if version.split('.').next() != Some(SUPPORTED_CLIENT) {
                    bail!("Unsupported client version {version} on {pc}, expected {SUPPORTED_CLIENT}.x.x");
                }
                Ok(())
            });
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

    fn resolve(&self, path: Option<String>) -> Option<PathBuf> {
        let path = path.filter(|p| !p.is_empty())?;
        Some(self.config.borrow().parent().map_or_else(|| PathBuf::from(&path), |dir| dir.join(&path)))
    }
}

impl Engine {
    fn load(script: &Script, path: &Path) -> Result<Rc<Self>> {
        debug!("Loading config from {}", path.display());
        let text = std::fs::read(path).with_context(|| format!("Unable to open config {}", path.display()))?;
        let lua = Lua::new();
        if let Some(dir) = path.parent() {
            let package: Table = lua.globals().get("package")?;
            package.set("path", format!("{}/?.lua", dir.display()))?;
        }
        let engine = Rc::new(Self {
            client: OnceCell::new(),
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
        remote::register(&api)?;
        info::register(&api)?;
        flow::register(&api)?;
        prompt::register(&api)?;
        register(&api)?;

        let name = file_name(path);
        engine.lua.load(text).set_name(format!("@{name}")).exec().map_err(|e| anyhow!(message(&e)))?;
        engine.loaded.set(true);
        let settings = engine.settings.get().with_context(|| format!("{name} doesn't call config{{...}}"))?;
        let http = HttpClient::new(script.agent.clone(), settings.http.clone());
        let _ = engine.client.set(ClientService::new(http));
        Ok(engine)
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

    /// Commands only run inside shortcuts, and those start after the config was loaded.
    pub fn client(&self) -> &ClientService {
        self.client.get().expect("the config is loaded")
    }

    fn settings(&self) -> &HubConfig {
        self.settings.get().expect("the config is loaded")
    }

    fn name(&self) -> String {
        self.settings().name.clone().unwrap_or_else(|| "Hotkey-hub".to_owned())
    }

    fn script(&self) -> Result<Rc<Script>> {
        self.script.upgrade().context("the app is closing")
    }

    fn set_global(&self, name: &str, value: &serde_json::Value) -> Result<()> {
        Ok(self.lua.globals().set(name, to_lua(&self.lua, value)?)?)
    }
}

/// Functions about the app itself.
fn register(api: &Api) -> Result<()> {
    api.add_sync("config", |lua, ctx, settings: Table| {
        if ctx.loaded.get() {
            bail!("can't be used inside a shortcut");
        }
        let settings = HubConfig::from_lua(lua, &settings).map_err(|e| match e.downcast::<mlua::Error>() {
            Ok(e) => anyhow!(message(&e)),
            Err(e) => e,
        })?;
        ctx.settings.set(settings).map_err(|_| anyhow!("should be called only once"))
    })?;
    api.add_sync("shortcut", shortcut)?;
    api.add_sync("persistVariable", |_, ctx, (name, value): (String, Value)| persist_variable(&ctx, &name, &value))?;
    api.add_sync("print", |lua, _, values: Variadic<Value>| {
        let tostring: Function = lua.globals().get("tostring")?;
        let texts = values.into_iter().map(|v| tostring.call::<String>(v)).collect::<mlua::Result<Vec<_>>>()?;
        info!("{}", texts.join(" "));
        Ok(())
    })?;
    api.add_sync("now", |_, _, ()| {
        Ok(i64::try_from(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis())?)
    })?;
    api.lua.globals().set("platform", if cfg!(windows) { "win32" } else { "linux" })?;

    api.add("reloadConfig", async |ctx: Ctx, path: Option<String>| {
        let script = ctx.script()?;
        script.reload_shortcuts(script.resolve(path), None).await
    })?;
    api.add("reloadVariables", async |ctx: Ctx, path: Option<String>| {
        let script = ctx.script()?;
        script.reload_shortcuts(None, script.resolve(path)).await
    })?;
    api.add("promptConfig", async |ctx: Ctx, message: Option<String>| {
        let script = ctx.script()?;
        let selected = script.prompt_config(message).await?;
        script.reload_shortcuts(Some(selected), None).await
    })
}

fn shortcut(
    _: &Lua,
    ctx: Ctx,
    (keys, name, function, Opts(opts)): (String, String, Function, Opts<ShortcutOpts>),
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
    shortcuts.push(Rc::new(Shortcut { keys, hotkey, name, function, behaviour, group }));
    Ok(())
}

fn persist_variable(ctx: &Ctx, name: &str, value: &Value) -> Result<()> {
    if ctx.api_names.borrow().contains(name) {
        bail!("\"{name}\" is the name of a function");
    }
    let script = ctx.script()?;
    let json = to_json(value).with_context(|| format!("\"{name}\""))?;
    ctx.lua.globals().set(name, value)?;
    // called by a shortcut of the previous config: the new one should see it too
    if let Some(current) = &*script.engine.borrow()
        && !Rc::ptr_eq(current, ctx)
    {
        current.set_global(name, &json)?;
    }
    script.variables.set(name, (!value.is_nil()).then_some(json))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
