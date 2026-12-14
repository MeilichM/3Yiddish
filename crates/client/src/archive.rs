//! Snapshot an archive for review without retaining a 250 MiB buffer. Android
//! document providers can return pipes, so neither seeking nor a size is assumed.
use crate::ZIP_LIMIT;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::Path,
};

pub struct Archive {
    pub(crate) name: String,
    pub(crate) bytes: u64,
    pub(crate) file: File,
}

impl Archive {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    #[cfg(not(target_os = "android"))]
    pub fn open(path: &Path) -> Result<Self> {
        let info = path.metadata()?;
        ensure!(
            info.is_file() && info.len() <= ZIP_LIMIT,
            "Choose a ZIP up to 250 MiB"
        );
        let name = path
            .file_name()
            .context("Missing filename")?
            .to_string_lossy()
            .into_owned();
        Self::stage(name, File::open(path)?, &std::env::temp_dir())
    }

    pub fn stage(name: String, mut source: impl Read, dir: &Path) -> Result<Self> {
        ensure!(
            name.to_ascii_lowercase().ends_with(".zip"),
            "Choose a ZIP archive"
        );
        ensure!(
            name.encode_utf16().count() <= 180,
            "Shorten the ZIP filename to 180 characters or fewer."
        );
        let mut header = [0; 4];
        source
            .read_exact(&mut header)
            .context("Incomplete ZIP header")?;
        ensure!(header == *b"PK\x03\x04", "Choose a non-empty ZIP archive");
        let mut file = tempfile::tempfile_in(dir).context("Cannot stage ZIP for review")?;
        file.write_all(&header)?;
        let mut bytes = 4;
        let mut buf = [0; 65536];
        loop {
            let n = match source.read(&mut buf) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if n == 0 {
                break;
            }
            bytes += n as u64;
            ensure!(bytes <= ZIP_LIMIT, "Choose a ZIP up to 250 MiB");
            file.write_all(&buf[..n])
                .context("Not enough temporary storage to stage ZIP")?;
        }
        ensure!(bytes > 4, "Incomplete ZIP archive");
        file.rewind()?;
        Ok(Self { name, bytes, file })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadProgress {
    Preparing,
    Uploading(u8),
    Confirming,
    Submitting,
}

impl std::fmt::Display for UploadProgress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preparing => f.write_str("Requesting upload…"),
            Self::Uploading(percent) => write!(f, "Uploading ZIP · {percent}%"),
            Self::Confirming => f.write_str("Waiting for storage confirmation…"),
            Self::Submitting => f.write_str("Submitting for review…"),
        }
    }
}

// Count bytes handed to the HTTP transport, not bytes acknowledged by storage.
// Only a successful PUT allows the caller to advance to Submitting.
pub(super) fn body(
    file: File,
    bytes: u64,
    progress: impl Fn(UploadProgress) + Send + 'static,
) -> reqwest::Body {
    use tokio::io::AsyncReadExt;
    let file = tokio::fs::File::from_std(file);
    progress(UploadProgress::Uploading(0));
    let stream = futures_util::stream::try_unfold(
        (file, 0u64, progress),
        move |(mut file, sent, progress)| async move {
            if sent == bytes {
                return Ok::<_, std::io::Error>(None);
            }
            let mut chunk = vec![0; (bytes - sent).min(65536) as usize];
            file.read_exact(&mut chunk).await?;
            let next = sent + chunk.len() as u64;
            if next == bytes {
                progress(UploadProgress::Confirming);
            } else if next * 100 / bytes != sent * 100 / bytes {
                progress(UploadProgress::Uploading((next * 100 / bytes) as u8));
            }
            Ok(Some((chunk, (file, next, progress))))
        },
    );
    reqwest::Body::wrap_stream(stream)
}
