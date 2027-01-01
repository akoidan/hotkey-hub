#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use client::HttpAgent;
use fake_pc::{Request, Requests};
use script::{Answer, Host, KeyState, LogLevel, Paths, PromptUi, Question, RgbConfig, Script};
use tempfile::TempDir;
use tokio::task::{JoinHandle, LocalSet};

#[derive(Default)]
pub struct FakeHost {
    pub hotkeys: RefCell<BTreeMap<u32, String>>,
    pub colors: RefCell<Vec<(String, KeyState)>>,
    pub rgb: RefCell<Option<RgbConfig>>,
    pub title: RefCell<String>,
    pub log_level: RefCell<Option<LogLevel>>,
    next_id: Cell<u32>,
}

impl Host for FakeHost {
    fn register_hotkey(&self, key: &str, modifiers: &[String]) -> Result<u32> {
        if key == "f24" {
            bail!("the hotkey is already used by another application");
        }
        let id = self.next_id.get() + 1;
        self.next_id.set(id);
        self.hotkeys.borrow_mut().insert(id, format!("{}+{key}", modifiers.join("+")));
        Ok(id)
    }

    fn unregister_hotkey(&self, id: u32) -> Result<()> {
        assert!(self.hotkeys.borrow_mut().remove(&id).is_some());
        Ok(())
    }

    fn set_window_title(&self, title: &str) {
        self.title.replace(title.to_owned());
    }

    fn set_log_level(&self, level: Option<LogLevel>) {
        self.log_level.replace(level);
    }

    fn update_color(&self, key: &str, state: KeyState) {
        self.colors.borrow_mut().push((key.to_owned(), state));
    }

    fn configure_rgb(&self, rgb: Option<&RgbConfig>) {
        self.rgb.replace(rgb.cloned());
    }
}

/// Gives prepared answers. Without one it waits until the prompt is closed.
#[derive(Default)]
pub struct FakeUi {
    pub answers: Mutex<Vec<Answer>>,
    pub asked: Mutex<Vec<String>>,
}

impl PromptUi for FakeUi {
    fn ask(&self, question: Question, stop: &tokio_util::sync::CancellationToken) -> Result<Answer> {
        let text = match question {
            Question::Select { message, choices } | Question::Multiselect { message, choices } => {
                format!("{message} {}", choices.join(","))
            }
            Question::Text { message, .. }
            | Question::Password { message }
            | Question::Number { message, .. }
            | Question::Confirm { message, .. } => message,
        };
        self.asked.lock().unwrap().push(text);
        if let Some(answer) = self.answers.lock().unwrap().pop() {
            return Ok(answer);
        }
        while !stop.is_cancelled() {
            std::thread::sleep(Duration::from_millis(5));
        }
        bail!("the prompt was cancelled")
    }
}

pub struct Test {
    pub script: Rc<Script>,
    pub host: Rc<FakeHost>,
    pub ui: Arc<FakeUi>,
    pub dir: TempDir,
    pub requests: Requests,
    pub header: String,
}

/// Runs a test on a `LocalSet`, like the app does.
pub fn run<F: Future<Output = ()>>(test: F) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, test);
}

pub async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

impl Test {
    /// Nothing is loaded yet. There are two PCs: msi and asus.
    pub async fn empty() -> Self {
        let dir = TempDir::new().unwrap();
        fake_pc::pair(dir.path()).unwrap();
        let requests = Requests::default();
        let msi = fake_pc::start("msi", "3.5.0", dir.path(), requests.clone()).await.unwrap();
        let asus = fake_pc::start("asus", "4.0.1-beta", dir.path(), requests.clone()).await.unwrap();
        let old = fake_pc::start("old", "2.9.0", dir.path(), requests.clone()).await.unwrap();
        let header =
            format!("OLD = \"127.0.0.1:{old}\" IPS = {{msi = \"127.0.0.1:{msi}\", asus = \"127.0.0.1:{asus}\"}} ");
        let agent = HttpAgent::new(dir.path()).unwrap();
        let (host, ui) = (Rc::new(FakeHost::default()), Arc::new(FakeUi::default()));
        let paths = Paths { config: dir.path().join("config.lua"), variables: dir.path().join("variables.json") };
        let script = Script::new(host.clone(), agent, ui.clone(), paths).unwrap();
        Self { script, host, ui, dir, requests, header }
    }

    /// `body` comes after `config{...}`.
    pub async fn new(body: &str) -> Self {
        let test = Self::empty().await;
        test.write("config.lua", &format!("config{{ips = IPS, name = 'test'}}\n{body}"));
        test.script.reload_shortcuts(None, None).await.unwrap();
        test.requests.lock().unwrap().clear();
        test
    }

    pub fn write(&self, file: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(file);
        // the addresses go to the first line, so line numbers stay the same
        std::fs::write(&path, format!("{}{text}", self.header)).unwrap();
        path
    }

    /// Replaces the whole config.
    pub async fn load(&self, text: &str) -> Result<()> {
        self.write("config.lua", text);
        self.script.reload_shortcuts(None, None).await
    }

    pub async fn load_error(&self, text: &str) -> String {
        format!("{:#}", self.load(text).await.unwrap_err())
    }

    /// Presses and waits until the shortcut ends.
    pub async fn run(&self, keys: &str) -> Result<()> {
        self.script.on_hotkey(self.script.hotkey_id(keys).unwrap()).await
    }

    pub async fn error(&self, keys: &str) -> String {
        format!("{:#}", self.run(keys).await.unwrap_err())
    }

    /// Presses and lets it run in the background.
    pub fn press(&self, keys: &str) -> JoinHandle<Result<()>> {
        let id = self.script.hotkey_id(keys).unwrap();
        let script = self.script.clone();
        tokio::task::spawn_local(async move { script.on_hotkey(id).await })
    }

    pub fn take_requests(&self) -> Vec<Request> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }

    /// Pressed keys since the last call: "msi:f1 asus:f2".
    pub fn pressed(&self) -> String {
        let requests = self.take_requests();
        let keys = requests.iter().filter(|r| r.url == "/keyboard/key-press");
        keys.map(|r| format!("{}:{}", r.pc, r.body["keys"][0].as_str().unwrap())).collect::<Vec<_>>().join(" ")
    }

    pub fn variables(&self) -> serde_json::Value {
        read_json(&self.dir.path().join("variables.json"))
    }
}

pub fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
