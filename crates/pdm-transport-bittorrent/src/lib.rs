//! BitTorrent adapter.
//!
//! A magnet link or torrent URL is handed to a real BitTorrent session
//! ([`librqbit`]) with DHT, trackers and peer connections. The selected file
//! is streamed in order, so the engine's part file, progress, pause and cancel
//! work exactly as they do for the other protocols.
//!
//! A torrent stream always starts at byte 0, so a reconnect asks the session
//! for a fresh stream and skips the bytes already on disk. Pieces from the
//! previous attempt stay in the per-source staging folder, so the skip reads
//! local data instead of the swarm. Resume is therefore owned by the
//! BitTorrent engine, which verifies piece hashes.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use librqbit::{AddTorrent, AddTorrentOptions, ManagedTorrent, Session, TorrentStatsState};
use pdm_core::{ByteRange, CancelToken, Capabilities, Protocol, ResourceInfo};
use pdm_protocol::{ByteStream, ProtocolAdapter, ProtocolError, TransferTarget};
use tokio_util::io::ReaderStream;
use url::Url;

type TorrentBytes = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

const METADATA_TIMEOUT: Duration = Duration::from_secs(120);

pub struct BitTorrentAdapter;

impl Default for BitTorrentAdapter {
    fn default() -> Self {
        Self
    }
}

impl BitTorrentAdapter {
    pub fn new() -> Self {
        Self
    }

    async fn session(&self, folder: &std::path::Path) -> Result<Arc<Session>, ProtocolError> {
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        Session::new(folder.to_path_buf())
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))
    }

    async fn add(
        &self,
        url: &str,
        folder: &std::path::Path,
    ) -> Result<(Arc<Session>, Arc<ManagedTorrent>), ProtocolError> {
        let session = self.session(folder).await?;
        let source = normalize_source(url)?;
        let options = AddTorrentOptions {
            only_files: Some(vec![0]),
            overwrite: true,
            ..Default::default()
        };
        // A local `.torrent` file is read here; a magnet link or a torrent
        // URL is handed to the session as is.
        let torrent = match local_torrent_path(&source)? {
            Some(path) => {
                let bytes = tokio::fs::read(&path)
                    .await
                    .map_err(|err| ProtocolError::Network(err.to_string()))?;
                AddTorrent::from_bytes(bytes)
            }
            None => AddTorrent::from_url(source),
        };
        let response = session
            .add_torrent(torrent, Some(options))
            .await
            .map_err(|err| ProtocolError::Network(format!("torrent add failed: {err}")))?;
        let handle = response
            .into_handle()
            .ok_or_else(|| ProtocolError::Protocol("torrent was not added".to_string()))?;
        match tokio::time::timeout(METADATA_TIMEOUT, handle.wait_until_initialized()).await {
            Ok(Ok(())) => Ok((session, handle)),
            // A failed metadata fetch is usually a lost tracker or a dead
            // peer, both of which a retry can recover. Report it as a network
            // error so the engine reconnects instead of failing the task.
            Ok(Err(err)) => Err(ProtocolError::Network(format!(
                "torrent metadata failed: {err}"
            ))),
            Err(_) => Err(ProtocolError::Timeout),
        }
    }
}

#[async_trait]
impl ProtocolAdapter for BitTorrentAdapter {
    fn protocol(&self) -> Protocol {
        Protocol::BitTorrent
    }

    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
        let folder = staging_folder("inspect");
        let (session, handle) = self.add(target.url.as_ref(), &folder).await?;
        let infos = handle
            .with_metadata(|metadata| metadata.file_infos.clone())
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        let file = infos
            .first()
            .ok_or_else(|| ProtocolError::Protocol("torrent has no files".to_string()))?;
        let total = Some(file.len);
        let name = file
            .relative_filename
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".to_string());
        let _ = session.stop().await;
        let _ = tokio::fs::remove_dir_all(&folder).await;

        let mut capabilities = Capabilities::single_stream(total.is_some());
        // Piece hashes are verified by the BitTorrent engine.
        capabilities.integrity_metadata = true;
        // A reconnect can continue at an offset: the adapter skips the bytes
        // that are already in the part file.
        capabilities.resume = true;
        Ok(ResourceInfo {
            protocol: Protocol::BitTorrent,
            requested_url: target.url.to_string(),
            final_url: target.url.to_string(),
            file_name: pdm_core::safe_file_name(&name),
            content_type: None,
            total_bytes: total,
            capabilities,
            etag: None,
            last_modified: None,
        })
    }

    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        let start = resume_offset(range)?;
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        // The folder is stable for a source, so a reconnect reuses the pieces
        // already downloaded instead of starting the swarm from zero.
        let folder = source_staging_folder(target.url.as_ref());
        let (session, handle) = self.add(target.url.as_ref(), &folder).await?;
        let stream = handle
            .clone()
            .stream(0)
            .await
            .map_err(|err| ProtocolError::Network(format!("torrent stream failed: {err}")))?;
        let length = stream.len();
        if start > length {
            let _ = session.stop().await;
            return Err(ProtocolError::Protocol(
                "resume offset is past the end of the torrent".to_string(),
            ));
        }
        let remaining = Some(length - start);
        let cleanup = Cleanup {
            session: Some(session),
            folder,
            handle,
        };
        let inner: TorrentBytes = Box::pin(ReaderStream::new(stream));
        Ok(Box::pin(TorrentDataStream {
            inner,
            skip: start,
            remaining,
            cancel,
            done: false,
            cleanup,
        }))
    }
}

/// The torrent session and its temporary data folder are released together.
struct Cleanup {
    session: Option<Arc<Session>>,
    folder: std::path::PathBuf,
    handle: Arc<ManagedTorrent>,
}

struct TorrentDataStream {
    inner: TorrentBytes,
    /// Bytes the caller already has on disk; they are dropped, not sent.
    skip: u64,
    remaining: Option<u64>,
    cancel: CancelToken,
    done: bool,
    cleanup: Cleanup,
}

impl TorrentDataStream {
    /// Trim `bytes` to what the caller still needs and publish the total.
    fn take(&mut self, bytes: Bytes) -> Bytes {
        match self.remaining {
            Some(left) if (bytes.len() as u64) > left => {
                let cut = left as usize;
                self.remaining = Some(0);
                bytes.slice(..cut)
            }
            Some(left) => {
                self.remaining = Some(left - bytes.len() as u64);
                bytes
            }
            None => bytes,
        }
    }
}

impl Stream for TorrentDataStream {
    type Item = Result<Bytes, ProtocolError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            if this.done {
                return Poll::Ready(None);
            }
            if this.cancel.is_cancelled() {
                this.done = true;
                return Poll::Ready(Some(Err(ProtocolError::Canceled)));
            }
            if this.remaining == Some(0) {
                this.done = true;
                return Poll::Ready(None);
            }
            // Surface a hard torrent failure instead of hanging on a dead
            // swarm. Network, not Protocol: the engine must reconnect.
            if matches!(this.cleanup.handle.stats().state, TorrentStatsState::Error) {
                this.done = true;
                return Poll::Ready(Some(Err(ProtocolError::Network(
                    "torrent session failed".to_string(),
                ))));
            }
            match this.inner.as_mut().poll_next(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    if this.skip > 0 {
                        let len = bytes.len() as u64;
                        if len <= this.skip {
                            this.skip -= len;
                            continue;
                        }
                        let cut = this.skip as usize;
                        this.skip = 0;
                        let rest = bytes.slice(cut..);
                        return Poll::Ready(Some(Ok(this.take(rest))));
                    }
                    return Poll::Ready(Some(Ok(this.take(bytes))));
                }
                Poll::Ready(Some(Err(err))) => {
                    this.done = true;
                    return Poll::Ready(Some(Err(ProtocolError::Network(err.to_string()))));
                }
                Poll::Ready(None) => {
                    this.done = true;
                    return Poll::Ready(None);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl Drop for TorrentDataStream {
    fn drop(&mut self) {
        if let Some(session) = self.cleanup.session.take() {
            let folder = self.cleanup.folder.clone();
            // Keep the piece folder when the transfer stopped early: the next
            // attempt resumes from it. Remove it only after every byte moved.
            let complete = self.remaining == Some(0);
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = session.stop().await;
                    if complete {
                        let _ = tokio::fs::remove_dir_all(folder).await;
                    }
                });
            }
        }
    }
}

fn normalize_source(url: &str) -> Result<String, ProtocolError> {
    if url.starts_with("magnet:") {
        return Ok(url.to_string());
    }
    if let Some(inner) = url.strip_prefix("torrent:") {
        if inner.starts_with("http://")
            || inner.starts_with("https://")
            || inner.starts_with("magnet:")
            || inner.starts_with("file:")
        {
            return Ok(inner.to_string());
        }
    }
    if url.starts_with("file:") {
        return Ok(url.to_string());
    }
    Err(ProtocolError::Unsupported)
}

/// A `file:` URL that points at a local `.torrent` file, if that is what
/// this source is. Everything else is left to the BitTorrent session.
fn local_torrent_path(source: &str) -> Result<Option<std::path::PathBuf>, ProtocolError> {
    let parsed = Url::parse(source)
        .map_err(|_| ProtocolError::Protocol("torrent source is not a URL".to_string()))?;
    if parsed.scheme() != "file" {
        return Ok(None);
    }
    let path = parsed
        .to_file_path()
        .map_err(|_| ProtocolError::Protocol("torrent file path is not local".to_string()))?;
    if path.extension().and_then(|ext| ext.to_str()) != Some("torrent") {
        return Err(ProtocolError::Protocol(
            "only .torrent files can be added from disk".to_string(),
        ));
    }
    Ok(Some(path))
}

fn staging_folder(kind: &str) -> std::path::PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("pdm-bt-{kind}-{}-{stamp}", std::process::id()))
}

/// Stable staging folder for one torrent source. A reconnect reuses the
/// pieces already on disk instead of re-downloading them from the swarm.
fn source_staging_folder(source: &str) -> std::path::PathBuf {
    // FNV-1a: small, no dependency, stable across runs.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in source.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    std::env::temp_dir().join(format!("pdm-bt-data-{hash:016x}"))
}

/// A torrent can only be resumed from the start of the file; the stream is
/// opened at 0 and the bytes already on disk are skipped.
fn resume_offset(range: Option<ByteRange>) -> Result<u64, ProtocolError> {
    match range {
        Some(range) if range.end != u64::MAX => Err(ProtocolError::RangeUnsupported),
        Some(range) => Ok(range.start),
        None => Ok(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnet_and_torrent_urls_are_accepted() {
        assert!(normalize_source("magnet:?xt=urn:btih:00").is_ok());
        assert!(normalize_source("torrent:https://example.com/a.torrent").is_ok());
        assert!(normalize_source("torrent:file:///tmp/a.torrent").is_ok());
        assert!(normalize_source("file:///tmp/a.torrent").is_ok());
        assert!(normalize_source("https://example.com/a.torrent").is_err());
        assert!(normalize_source("ftp://example.com/a.torrent").is_err());
    }

    #[test]
    fn a_reconnect_resumes_at_the_saved_offset() {
        assert_eq!(resume_offset(None).unwrap(), 0);
        assert_eq!(
            resume_offset(Some(ByteRange::new(4096, u64::MAX).unwrap())).unwrap(),
            4096
        );
        assert!(matches!(
            resume_offset(Some(ByteRange::new(0, 99).unwrap())),
            Err(ProtocolError::RangeUnsupported)
        ));
    }

    #[test]
    fn the_staging_folder_is_stable_for_a_source() {
        let first = source_staging_folder("magnet:?xt=urn:btih:abc");
        let second = source_staging_folder("magnet:?xt=urn:btih:abc");
        let other = source_staging_folder("magnet:?xt=urn:btih:def");
        assert_eq!(first, second);
        assert_ne!(first, other);
    }

    #[test]
    fn only_local_torrent_files_are_read() {
        let folder = std::env::temp_dir();
        let torrent = Url::from_file_path(folder.join("pdm-test-a.torrent"))
            .unwrap()
            .to_string();
        let other = Url::from_file_path(folder.join("pdm-test-a.iso"))
            .unwrap()
            .to_string();
        assert!(local_torrent_path(&torrent).unwrap().is_some());
        assert!(local_torrent_path(&other).is_err());
        assert!(local_torrent_path("magnet:?xt=urn:btih:00")
            .unwrap()
            .is_none());
    }
}
