use std::cell::RefCell;

use anyhow::Result;
use native::Hotkeys;
use rgb::RgbService;
use script::{Host, KeyState, LogLevel, RgbConfig};
use tokio::sync::mpsc;

use crate::logger;

/// Connects scripts with the hotkeys and the keyboard lights of this PC.
pub struct LocalPc {
    hotkeys: RefCell<Hotkeys>,
    rgb: RefCell<RgbService>,
    /// Of the public key of this PC.
    fingerprint: String,
    /// From the command line, wins over the config.
    log_level: Option<LogLevel>,
}

impl LocalPc {
    /// Ids of pressed hotkeys go to `pressed`.
    pub fn new(pressed: mpsc::UnboundedSender<u32>, fingerprint: String, log_level: Option<LogLevel>) -> Result<Self> {
        let hotkeys = Hotkeys::new(move |id| {
            let _ = pressed.send(id);
        })?;
        Ok(Self { hotkeys: RefCell::new(hotkeys), rgb: RefCell::default(), fingerprint, log_level })
    }

    pub fn teardown(&self) {
        self.hotkeys.borrow_mut().cleanup_hotkeys();
        self.rgb.borrow_mut().teardown();
    }
}

impl Host for LocalPc {
    fn register_hotkey(&self, key: &str, modifiers: &[String]) -> Result<u32> {
        self.hotkeys.borrow_mut().register_hotkey(key, modifiers)
    }

    fn unregister_hotkey(&self, id: u32) -> Result<()> {
        self.hotkeys.borrow_mut().unregister_hotkey(id)
    }

    fn set_window_title(&self, title: &str) {
        native::set_window_title(&format!("[{}] {title}", self.fingerprint));
    }

    fn set_log_level(&self, level: Option<LogLevel>) {
        logger::set_level(self.log_level.or(level).unwrap_or_default());
    }

    fn update_color(&self, key: &str, state: KeyState) {
        let state = match state {
            KeyState::On => rgb::KeyState::On,
            KeyState::Off => rgb::KeyState::Off,
            KeyState::Error => rgb::KeyState::Error,
        };
        self.rgb.borrow().update_color(key, state);
    }

    fn configure_rgb(&self, config: Option<&RgbConfig>) {
        self.rgb.borrow_mut().setup(config.map(|c| rgb::RgbConfig {
            device_name: c.device_name.clone(),
            client_name: c.client_name.clone(),
            on_led: c.on_led,
            off_led: c.off_led,
            error_led: c.error_led,
            server_addr: c.server_addr.clone(),
            server_port: c.server_port,
            key_map_fn: c.key_map_fn.clone(),
        }));
    }
}
