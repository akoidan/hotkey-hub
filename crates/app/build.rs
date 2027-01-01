//! Puts `hotkey-hub.d.lua` into the app. It's made from the source of the `script` crate, so it always fits this version.

use std::path::Path;

fn main() {
    for path in ["../script/src", "../client/src/dtos.rs", "../api-docs/src"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let docs = api_docs::generate().expect("Lua types");
    let out = std::env::var_os("OUT_DIR").expect("OUT_DIR");
    std::fs::write(Path::new(&out).join("hotkey-hub.d.lua"), docs.lua_types).expect("hotkey-hub.d.lua");
}
