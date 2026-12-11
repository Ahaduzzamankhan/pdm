//! Protocol-independent storage for the Universal Protocol Engine.
//!
//! A transfer writes into a temporary part file at absolute offsets. Only a
//! fully verified, fully written file is renamed to its final name. Resume
//! state is written to a separate checkpoint file and must pass a validator
//! check before any byte of it is trusted.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pdm_core::{ResumeCheckpoint, SegmentProgress};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("write of {length} bytes at {offset} exceeds the file size {total}")]
    OutOfBounds {
        offset: u64,
        length: u64,
        total: u64,
    },
    #[error("part file has {actual} bytes, expected {expected}")]
    LengthMismatch { expected: u64, actual: u64 },
    #[error("destination already exists: {0}")]
    DestinationExists(String),
    #[error("checkpoint is invalid: {0}")]
    Checkpoint(String),
    #[error("integrity check failed: {0}")]
    Integrity(String),
}

/// A temporary file that accepts positioned writes. The file length is fixed
/// up front when the resource size is known, so offsets are always valid.
pub struct PartFile {
    file: Arc<Mutex<File>>,
    path: PathBuf,
    total: Option<u64>,
}

impl PartFile {
    /// Open or create a part file. When `total` is known the file is sized to
    /// it, which preserves already written bytes on resume.
    pub async fn open(path: impl Into<PathBuf>, total: Option<u64>) -> Result<Self, StorageError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(&path)
            .await?;
        if let Some(total) = total {
            if file.metadata().await?.len() != total {
                file.set_len(total).await?;
            }
        }
        Ok(Self {
            file: Arc::new(Mutex::new(file)),
            path,
            total,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// Write `data` at an absolute file offset. Writes are serialized, so
    /// concurrent segments cannot interleave inside one buffer.
    pub async fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), StorageError> {
        if data.is_empty() {
            return Ok(());
        }
        if let Some(total) = self.total {
            let end = offset
                .checked_add(data.len() as u64)
                .ok_or(StorageError::OutOfBounds {
                    offset,
                    length: data.len() as u64,
                    total,
                })?;
            if end > total {
                return Err(StorageError::OutOfBounds {
                    offset,
                    length: data.len() as u64,
                    total,
                });
            }
        }
        let mut file = self.file.lock().await;
        file.seek(SeekFrom::Start(offset)).await?;
        file.write_all(data).await?;
        Ok(())
    }

    /// Flush user-space buffers and the OS cache for this file.
    pub async fn sync(&self) -> Result<(), StorageError> {
        let mut file = self.file.lock().await;
        file.flush().await?;
        file.sync_all().await?;
        Ok(())
    }

    pub async fn len(&self) -> Result<u64, StorageError> {
        Ok(self.file.lock().await.metadata().await?.len())
    }

    pub async fn is_empty(&self) -> Result<bool, StorageError> {
        Ok(self.len().await? == 0)
    }

    /// Verify the final length and move the part file to its destination.
    /// An existing destination is never overwritten. The file handle is
    /// closed before the rename, which Windows requires.
    pub async fn finalize(self, destination: &Path) -> Result<(), StorageError> {
        self.sync().await?;
        let actual = self.len().await?;
        if let Some(expected) = self.total {
            if actual != expected {
                return Err(StorageError::LengthMismatch { expected, actual });
            }
        }
        if tokio::fs::try_exists(destination).await? {
            return Err(StorageError::DestinationExists(
                destination.display().to_string(),
            ));
        }
        if let Some(parent) = destination.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent).await?;
            }
        }
        drop(self.file);
        tokio::fs::rename(&self.path, destination).await?;
        Ok(())
    }

    /// Delete the part file. Used when a checkpoint is rejected.
    pub async fn discard(self) -> Result<(), StorageError> {
        drop(self.file);
        match tokio::fs::remove_file(&self.path).await {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// On-disk shape of a checkpoint. The version lets a future format change
/// reject old data instead of misreading it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCheckpoint {
    pub version: u32,
    #[serde(flatten)]
    pub state: ResumeCheckpoint,
}

pub const CHECKPOINT_VERSION: u32 = 1;

impl StoredCheckpoint {
    pub fn new(state: ResumeCheckpoint) -> Self {
        Self {
            version: CHECKPOINT_VERSION,
            state,
        }
    }

    /// Reject a checkpoint whose version or validators do not match.
    pub fn validate(&self, total: Option<u64>, etag: Option<&str>) -> Result<(), StorageError> {
        if self.version != CHECKPOINT_VERSION {
            return Err(StorageError::Checkpoint(format!(
                "unsupported version {}",
                self.version
            )));
        }
        if !self.state.compatible(total, etag) {
            return Err(StorageError::Checkpoint(
                "resource size or validator changed".to_string(),
            ));
        }
        for segment in &self.state.segments {
            if segment.downloaded > segment.end.saturating_sub(segment.start) + 1 {
                return Err(StorageError::Checkpoint(format!(
                    "segment {} claims more bytes than its range",
                    segment.index
                )));
            }
        }
        Ok(())
    }
}

/// Write a checkpoint atomically: temp file first, then replace.
pub async fn save_checkpoint(
    path: &Path,
    checkpoint: &StoredCheckpoint,
) -> Result<(), StorageError> {
    let text =
        serde_json::to_vec(checkpoint).map_err(|err| StorageError::Checkpoint(err.to_string()))?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let temp = path.with_extension("json.tmp");
    {
        let mut file = File::create(&temp).await?;
        file.write_all(&text).await?;
        file.sync_all().await?;
    }
    // Windows rename does not replace an existing file, so remove the old
    // checkpoint first. A crash in this window only loses one checkpoint.
    match tokio::fs::remove_file(path).await {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    tokio::fs::rename(&temp, path).await?;
    Ok(())
}

pub async fn load_checkpoint(path: &Path) -> Result<Option<StoredCheckpoint>, StorageError> {
    let text = match tokio::fs::read(path).await {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let checkpoint: StoredCheckpoint =
        serde_json::from_slice(&text).map_err(|err| StorageError::Checkpoint(err.to_string()))?;
    Ok(Some(checkpoint))
}

/// Segment list helper: clamp every reported segment to its own range.
pub fn sanitize_segments(segments: &mut [SegmentProgress]) {
    for segment in segments.iter_mut() {
        let limit = segment.end.saturating_sub(segment.start).saturating_add(1);
        segment.downloaded = segment.downloaded.min(limit);
    }
}

/// SHA-256 of a file, read with a fixed 64 KiB buffer off the async runtime.
pub async fn sha256_file(path: &Path) -> Result<String, StorageError> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&path)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok::<String, StorageError>(format!("{:x}", hasher.finalize()))
    })
    .await
    .map_err(|err| StorageError::Integrity(format!("hash task failed: {err}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn temp_part(total: Option<u64>) -> (tempfile::TempDir, PartFile) {
        let dir = tempfile::tempdir().unwrap();
        let part = PartFile::open(dir.path().join("file.part"), total)
            .await
            .unwrap();
        (dir, part)
    }

    #[tokio::test]
    async fn positioned_writes_allow_out_of_order_segments() {
        let (dir, part) = temp_part(Some(6)).await;
        part.write_at(3, b"def").await.unwrap();
        part.write_at(0, b"abc").await.unwrap();
        part.sync().await.unwrap();
        let bytes = tokio::fs::read(dir.path().join("file.part")).await.unwrap();
        assert_eq!(bytes, b"abcdef");
    }

    #[tokio::test]
    async fn write_past_known_length_is_rejected() {
        let (_dir, part) = temp_part(Some(4)).await;
        let err = part.write_at(2, b"abc").await.unwrap_err();
        assert!(matches!(err, StorageError::OutOfBounds { .. }));
    }

    #[tokio::test]
    async fn finalize_does_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let part = PartFile::open(dir.path().join("file.part"), Some(3))
            .await
            .unwrap();
        part.write_at(0, b"abc").await.unwrap();
        let dest = dir.path().join("final.bin");
        tokio::fs::write(&dest, b"keep").await.unwrap();
        let err = part.finalize(&dest).await.unwrap_err();
        assert!(matches!(err, StorageError::DestinationExists(_)));
        assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"keep");
    }

    #[tokio::test]
    async fn checkpoint_round_trips_and_rejects_changed_resource() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let checkpoint = StoredCheckpoint::new(ResumeCheckpoint {
            total_bytes: Some(10),
            etag: Some("v1".to_string()),
            last_modified: None,
            segments: vec![SegmentProgress {
                index: 0,
                start: 0,
                end: 9,
                downloaded: 4,
            }],
        });
        save_checkpoint(&path, &checkpoint).await.unwrap();
        let loaded = load_checkpoint(&path).await.unwrap().unwrap();
        assert!(loaded.validate(Some(10), Some("v1")).is_ok());
        assert!(loaded.validate(Some(10), Some("v2")).is_err());
        assert!(loaded.validate(Some(11), Some("v1")).is_err());
    }

    #[tokio::test]
    async fn integrity_hash_matches_known_vector() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc.bin");
        tokio::fs::write(&path, b"abc").await.unwrap();
        assert_eq!(
            sha256_file(&path).await.unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
