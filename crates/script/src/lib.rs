//! Runs a Lua config and gives it the API. `types/hotkey-hub.d.lua` and CONFIG.md are generated from this crate.

mod api;
mod app;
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

pub use engine::{Host, KeyState, Paths, Script};
pub use pairing::pair;
pub use prompt::{Answer, PromptService, PromptUi, Question, TerminalUi};
pub use settings::{DEFAULT_PORT, LogLevel, RgbConfig};
