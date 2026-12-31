use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use client::{FileContent, FileUpload};
use serde::Deserialize;
use serde::de::{Deserializer, Error, Visitor};

use crate::engine::Engine;

/// Needs exactly one of `srcPath`, `srcBin` and `srcB64`
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileToUpload {
    /// File or folder on this PC. A relative path starts at the folder of the config
    src_path: Option<String>,
    /// Content of the file, any Lua string
    src_bin: Option<Binary>,
    /// Content of the file in base64
    src_b64: Option<String>,
    /// Full path on the remote PC, or a path inside of its Downloads folder: "a.txt", "maps/a.txt". If it ends with / the file keeps its name and goes into this folder. Default is the name from `srcPath`
    dest_path: Option<String>,
    /// Who will own the file. On Linux only root can choose another user
    user: Option<String>,
    /// Like in chmod, e.g. "755". Only for Linux PCs. For a folder it's set on all files in it
    permissions: Option<String>,
}

/// Lua strings can have any bytes.
struct Binary(Vec<u8>);

struct BinaryVisitor;

impl Visitor<'_> for BinaryVisitor {
    type Value = Binary;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string")
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Binary, E> {
        Ok(Binary(text.as_bytes().to_vec()))
    }

    fn visit_bytes<E: Error>(self, data: &[u8]) -> Result<Binary, E> {
        Ok(Binary(data.to_vec()))
    }
}

impl<'de> Deserialize<'de> for Binary {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BinaryVisitor)
    }
}

/// Finds the files on another thread, a big folder would delay key presses.
pub async fn prepare(ctx: &Engine, mut files: Vec<FileToUpload>) -> Result<Vec<FileUpload>> {
    ensure!(!files.is_empty(), "there are no files to upload");
    for file in &mut files {
        if let Some(path) = ctx.resolve(file.src_path.take()) {
            file.src_path = Some(path.to_str().context("srcPath isn't valid Unicode")?.to_owned());
        }
    }
    tokio::task::spawn_blocking(move || {
        let mut result = Vec::new();
        for (i, file) in files.into_iter().enumerate() {
            add(file, &mut result).with_context(|| format!("file {}", i + 1))?;
        }
        Ok(result)
    })
    .await?
}

fn add(file: FileToUpload, result: &mut Vec<FileUpload>) -> Result<()> {
    let FileToUpload { src_path, src_bin, src_b64, dest_path, user, permissions } = file;
    let mut push = |path: String, content: FileContent| {
        // a folder without x isn't usable
        let permissions = if path.ends_with('/') { None } else { permissions.clone() };
        result.push(FileUpload { path, content, permissions, user: user.clone() });
    };
    let content = match (src_path, src_bin, src_b64) {
        (Some(source), None, None) => {
            let source = Path::new(&source);
            let info = fs::metadata(source).with_context(|| format!("Unable to read {}", source.display()))?;
            let target = target(dest_path, source.file_name().and_then(|name| name.to_str()))?;
            if info.is_dir() {
                return add_folder(source, &target, &mut push);
            }
            push(target, FileContent::Disk { path: source.to_owned(), size: info.len() });
            return Ok(());
        }
        (None, Some(data), None) => data.0,
        (None, None, Some(text)) => BASE64_STANDARD.decode(text.trim()).context("srcB64 isn't valid base64")?,
        _ => bail!("it needs exactly one of srcPath, srcBin and srcB64"),
    };
    push(target(dest_path, None)?, FileContent::Memory(content));
    Ok(())
}

fn target(dest_path: Option<String>, name: Option<&str>) -> Result<String> {
    let folder = match dest_path.map(|path| path.replace('\\', "/")) {
        Some(path) if !path.ends_with('/') => return Ok(path),
        folder => folder.unwrap_or_default(),
    };
    let name = name.context("destPath should have a file name, there is no name to take from srcPath")?;
    Ok(format!("{folder}{name}"))
}

fn add_folder(source: &Path, target: &str, push: &mut impl FnMut(String, FileContent)) -> Result<()> {
    let entries = fs::read_dir(source).and_then(Iterator::collect::<Result<Vec<_>, _>>);
    let mut entries = entries.with_context(|| format!("Unable to read {}", source.display()))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    if entries.is_empty() {
        push(format!("{target}/"), FileContent::Memory(Vec::new()));
    }
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_str().with_context(|| format!("{} isn't valid Unicode", path.display()))?;
        let info = fs::metadata(&path).with_context(|| format!("Unable to read {}", path.display()))?;
        let target = format!("{target}/{name}");
        if info.is_dir() {
            // it can lead back to a folder above and never end
            ensure!(!entry.file_type()?.is_symlink(), "{} is a link to a folder", path.display());
            add_folder(&path, &target, push)?;
        } else {
            push(target, FileContent::Disk { path, size: info.len() });
        }
    }
    Ok(())
}
