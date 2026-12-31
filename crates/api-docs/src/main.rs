//! Writes `types/hotkey-hub.d.lua` and `CONFIG.md`: `cargo run -p api-docs`. Git ignores both, a release has them.

use anyhow::{Context, Result};

fn main() -> Result<()> {
    let docs = api_docs::generate()?;
    let root = api_docs::root();
    std::fs::create_dir_all(root.join("types"))?;
    for (file, text) in [("types/hotkey-hub.d.lua", docs.lua_types), ("CONFIG.md", docs.config_md)] {
        std::fs::write(root.join(file), text).with_context(|| format!("Unable to write {file}"))?;
        println!("{file} is written");
    }
    Ok(())
}
