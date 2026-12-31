use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use reqwest::Method;

use crate::dtos::UploadedFile;
use crate::http_client::{HttpClient, RequestOptions};

/// A file on its way to a remote PC.
pub struct FileUpload {
    /// Where it's saved: a full path, or a path inside of Downloads. Only a folder is created if it ends with `/`.
    pub path: String,
    pub content: FileContent,
    /// Like in chmod, "755".
    pub permissions: Option<String>,
    pub user: Option<String>,
}

#[derive(Clone)]
pub enum FileContent {
    /// Read while it's being sent, so it can be bigger than the memory.
    Disk {
        path: PathBuf,
        size: u64,
    },
    Memory(Vec<u8>),
}

impl FileContent {
    pub fn size(&self) -> u64 {
        match self {
            Self::Disk { size, .. } => *size,
            Self::Memory(data) => data.len() as u64,
        }
    }
}

pub struct FileService {
    http: Rc<HttpClient>,
}

impl FileService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn upload(&self, client: &str, files: &[FileUpload], overwrite: bool) -> Result<Vec<UploadedFile>> {
        let query: &[_] = if overwrite { &[("overwrite", "true")] } else { &[] };
        let options = RequestOptions::<()> { query, files, ..Default::default() };
        self.http.request(Method::POST, client, "/file", options).await
    }
}
