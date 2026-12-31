//! Makes Lua types and `CONFIG.md` from the source of the `script` crate.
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

use anyhow::Result;

pub struct Docs {
    pub lua_types: String,
    pub config_md: String,
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn generate() -> Result<Docs> {
    let api = source::read(&root().join("crates"))?;
    Ok(Docs { lua_types: lua::render(&api), config_md: markdown::render(&api) })
}
