//! BitTorrent adapter.
//!
//! A magnet link or torrent URL is handed to a real BitTorrent session
//! ([`librqbit`]) with DHT, trackers and peer connections. The selected file
//! is streamed in order, so the engine's part file, progress, pause and cancel
//! work exactly as they do for the other protocols.
//!
//! Ranges are not offered: a torrent stream starts at the beginning. Resume
//! is therefore owned by the BitTorrent engine, which verifies piece hashes.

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
            .map_err(|err| ProtocolError::Protocol(format!("torrent add failed: {err}")))?;
        let handle = response
            .into_handle()
            .ok_or_else(|| ProtocolError::Protocol("torrent was not added".to_string()))?;
        match tokio::time::timeout(METADATA_TIMEOUT, handle.wait_until_initialized()).await {
            Ok(Ok(())) => Ok((session, handle)),
            Ok(Err(err)) => Err(ProtocolError::Protocol(format!(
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
        if range.is_some() {
            return Err(ProtocolError::RangeUnsupported);
        }
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        let folder = staging_folder("data");
        let (session, handle) = self.add(target.url.as_ref(), &folder).await?;
        let stream = handle
            .clone()
            .stream(0)
            .await
            .map_err(|err| ProtocolError::Protocol(format!("torrent stream failed: {err}")))?;
        let remaining = Some(stream.len());
        let cleanup = Cleanup {
            session: Some(session),
            folder,
            handle,
        };
        let inner: TorrentBytes = Box::pin(ReaderStream::new(stream));
        Ok(Box::pin(TorrentDataStream {
            inner,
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
    remaining: Option<u64>,
    cancel: CancelToken,
    done: bool,
    cleanup: Cleanup,
}

impl Stream for TorrentDataStream {
    type Item = Result<Bytes, ProtocolError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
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
        // Surface a hard torrent failure instead of hanging on a dead swarm.
        if matches!(this.cleanup.handle.stats().state, TorrentStatsState::Error) {
            this.done = true;
            return Poll::Ready(Some(Err(ProtocolError::Protocol(
                "torrent session failed".to_string(),
            ))));
        }
        match this.inner.as_mut().poll_next(cx) {
            Poll::Ready(Some(Ok(bytes))) => {
                let bytes = match this.remaining {
                    Some(left) if (bytes.len() as u64) > left => {
                        let cut = left as usize;
                        this.remaining = Some(0);
                        bytes.slice(..cut)
                    }
                    Some(left) => {
                        this.remaining = Some(left - bytes.len() as u64);
                        bytes
                    }
                    None => bytes,
                };
                Poll::Ready(Some(Ok(bytes)))
            }
            Poll::Ready(Some(Err(err))) => {
                this.done = true;
                Poll::Ready(Some(Err(ProtocolError::Network(err.to_string()))))
            }
            Poll::Ready(None) => {
                this.done = true;
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for TorrentDataStream {
    fn drop(&mut self) {
        if let Some(session) = self.cleanup.session.take() {
            let folder = self.cleanup.folder.clone();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = session.stop().await;
                    let _ = tokio::fs::remove_dir_all(folder).await;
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
