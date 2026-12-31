//! Writes `types/hotkey-hub.d.lua` and `CONFIG.md` from the source of the `script` crate: `cargo run -p api-docs`.
//!
//! What it reads:
//! * `api.add("name", function)` in the `register` function of every file, a file is a section
//! * `///` comments, names and types of these functions, and of the structs and enums they use
//! * `//!` comments: the first line is the title of the section
//!
//! Two lists in the comment of a function describe what a name doesn't say:
//! ```text
//! # Arguments
//! * `wid` - Window id
//! * `catch: fun(message: string)` - The type can be given here if Rust only knows that it's a function or a table
//!
//! # Returns
//! `pid` - Name of the result
//! ```

mod lua;
mod markdown;
mod model;
mod source;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn main() -> Result<()> {
    let api = source::read(&root().join("crates"))?;
    for (file, text) in [("types/hotkey-hub.d.lua", lua::render(&api)), ("CONFIG.md", markdown::render(&api))] {
        std::fs::write(root().join(file), text).with_context(|| format!("Unable to write {file}"))?;
        println!("{file} is written");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_types_are_up_to_date() {
        let api = source::read(&root().join("crates")).unwrap();
        let file = std::fs::read_to_string(root().join("types/hotkey-hub.d.lua")).unwrap();
        let current = file.replace("\r\n", "\n") == lua::render(&api);
        assert!(current, "types/hotkey-hub.d.lua is old, run: cargo run -p api-docs");
    }
}
