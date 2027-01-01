//! Hotkeys and other calls to the OS of this PC.
//!
//! Every OS has a module with the same `Hotkeys` struct and `set_window_title` function.
//! Waiting for keys blocks, so it has its own thread that only reports ids of pressed hotkeys.
#![allow(unsafe_code)]

#[cfg_attr(windows, path = "win32/mod.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
#[cfg_attr(target_os = "macos", path = "macos/mod.rs")]
mod os;

pub use os::{Hotkeys, set_window_title};
