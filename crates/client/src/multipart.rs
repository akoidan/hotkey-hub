use std::io::{Cursor, Error};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::Body;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::multipart::{Form, Part};
use tokio::fs::File;
use tokio::time::Instant;
use tokio_util::io::ReaderStream;

use crate::services::file::{FileContent, FileUpload};

const CHUNK: usize = 256 * 1024;
/// Slow networks and disks need more than a usual request.
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

/// When a request has to give up. An upload can take any time while it's moving.
#[derive(Clone)]
pub struct Deadline {
    timeout: Duration,
    at: Arc<Mutex<Instant>>,
}

impl Deadline {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout, at: Arc::new(Mutex::new(Instant::now() + timeout)) }
    }

    fn moved(&self) {
        *self.at.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + self.timeout.max(LONGEST_PAUSE);
    }

    fn get(&self) -> Instant {
        *self.at.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` if it was too late.
    pub async fn wait<F: Future>(&self, work: F) -> Option<F::Output> {
        let mut work = std::pin::pin!(work);
        loop {
            let at = self.get();
            match tokio::time::timeout_at(at, &mut work).await {
                Ok(result) => return Some(result),
                Err(_) if self.get() > at => {}
                Err(_) => return None,
            }
        }
    }
}

pub fn form(files: &[FileUpload], deadline: &Deadline) -> Result<Form> {
    files.iter().try_fold(Form::new(), |form, file| {
        let part = part(file, deadline).with_context(|| file.path.clone())?;
        Ok(form.part("files", part))
    })
}

fn part(file: &FileUpload, deadline: &Deadline) -> Result<Part> {
    let mut headers = HeaderMap::new();
    for (name, value) in [("x-file-mode", &file.permissions), ("x-file-user", &file.user)] {
        if let Some(value) = value {
            headers.insert(name, HeaderValue::from_bytes(value.as_bytes())?);
        }
    }
    let part = Part::stream_with_length(body(file.content.clone(), deadline.clone()), file.content.size());
    Ok(part.file_name(file.path.clone()).headers(headers))
}

fn body(content: FileContent, deadline: Deadline) -> Body {
    let moved = move |_: &_| deadline.moved();
    match content {
        // opened only when its turn comes, there can be thousands
        FileContent::Disk { path, .. } => {
            let open = async move {
                let file = File::open(&path).await;
                let file = file.map_err(|e| Error::new(e.kind(), format!("Unable to read {}: {e}", path.display())))?;
                Ok::<_, Error>(ReaderStream::with_capacity(file, CHUNK))
            };
            Body::wrap_stream(stream::once(open).try_flatten().inspect(moved))
        }
        FileContent::Memory(data) => {
            Body::wrap_stream(ReaderStream::with_capacity(Cursor::new(data), CHUNK).inspect(moved))
        }
    }
}
