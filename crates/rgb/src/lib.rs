//! Shows running shortcuts on the keyboard through an OpenRGB server.

mod protocol;
mod service;

pub use protocol::Color;
pub use service::{KeyMap, KeyState, RgbConfig, RgbService};
