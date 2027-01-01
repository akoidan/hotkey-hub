//! Runs a Lua config and gives it the API. `types/hotkey-hub.d.lua` and CONFIG.md are generated from this crate.

mod api;
mod app;
mod builder;
mod engine;
mod flow;
mod info;
mod keys;
mod lock;
mod pairing;
mod prompt;
mod remote;
mod run;
mod settings;
mod setup;
mod shortcut;
mod upload;
mod variables;
mod watch;

pub use builder::{create_config, update_types};
pub use engine::{Host, KeyState, Paths, Script};
pub use pairing::pair;
pub use prompt::{Answer, PromptService, PromptUi, Question, TerminalUi};
pub use settings::{DEFAULT_PORT, LogLevel, RgbConfig};
