use std::{error::Error, fmt, io, path::Path};

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

#[derive(Debug)]
pub enum DownloadError {
    Http(reqwest::Error),
    Io(io::Error),
    LengthMismatch { expected: u64, received: u64 },
}

#[derive(Debug, Clone, Copy)]
pub struct DownloadProgress {
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
pub enum PackageProgress {
    Downloading(DownloadProgress),
    Extracting(ExtractionProgress),
}

#[derive(Debug, Clone, Copy)]
pub struct ExtractionProgress {
    pub processed_entries: usize,
    pub total_entries: usize,
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(error) => write!(f, "package download request failed: {error}"),
            Self::Io(error) => write!(f, "could not write downloaded package: {error}"),
            Self::LengthMismatch { expected, received } => write!(
                f,
                "download was incomplete: expected {expected} bytes, received {received}"
            ),
        }
    }
}
impl Error for DownloadError {}
impl From<reqwest::Error> for DownloadError {
    fn from(e: reqwest::Error) -> Self {
        Self::Http(e)
    }
}
impl From<io::Error> for DownloadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

struct RemoveOnDrop<'a> {
    path: &'a Path,
    armed: bool,
}

impl<'a> RemoveOnDrop<'a> {
    fn new(path: &'a Path) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for RemoveOnDrop<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(self.path);
        }
    }
}

pub async fn download(
    client: &reqwest::Client,
    url: &str,
    temporary: &Path,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<(), DownloadError> {
    let mut cleanup = RemoveOnDrop::new(temporary);
    let response = client.get(url).send().await?.error_for_status()?;
    let total_bytes = response.content_length();
    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(temporary).await?;
    let mut received_bytes = 0_u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        received_bytes += chunk.len() as u64;
        on_progress(DownloadProgress {
            received_bytes,
            total_bytes,
        });
    }
    file.flush().await?;
    if let Some(expected) = total_bytes
        && received_bytes != expected
    {
        return Err(DownloadError::LengthMismatch {
            expected,
            received: received_bytes,
        });
    }
    cleanup.disarm();
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/package_downloader.rs"]
mod tests;
