//! SFTP adapter over SSH.
//!
//! Host keys are checked against the user's OpenSSH `known_hosts` file. An
//! unknown or changed host key is rejected; there is no "accept anything"
//! mode. Password authentication is supported. Reads use arbitrary offsets,
//! so resume and parallel ranges work.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use pdm_core::{ByteRange, CancelToken, Capabilities, Protocol, ResourceInfo};
use pdm_protocol::{ByteStream, ProtocolAdapter, ProtocolError, TransferTarget};
use percent_encoding::percent_decode_str;
use russh::client;
use russh::keys::PublicKeyOrCertificate;
use russh_sftp::client::SftpSession;
use tokio::io::{AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

pub struct SftpAdapter {
    connect_timeout: Duration,
}

impl Default for SftpAdapter {
    fn default() -> Self {
        Self {
            connect_timeout: CONNECT_TIMEOUT,
        }
    }
}

impl SftpAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    async fn connect(
        &self,
        url: &Url,
        auth: &pdm_protocol::Auth,
    ) -> Result<(client::Handle<KnownHostsHandler>, SftpSession, String), ProtocolError> {
        let host = url
            .host_str()
            .ok_or_else(|| ProtocolError::Protocol("SFTP URL has no host".to_string()))?
            .to_string();
        let port = url.port().unwrap_or(22);
        let user = match auth {
            pdm_protocol::Auth::Basic { username, .. } => username.clone(),
            _ => url.username().to_string(),
        };
        if user.is_empty() {
            return Err(ProtocolError::Authentication(
                "SFTP needs a user name".to_string(),
            ));
        }
        let password = match auth {
            pdm_protocol::Auth::Basic { password, .. } => password.clone(),
            _ => url.password().unwrap_or("").to_string(),
        };
        if password.is_empty() {
            return Err(ProtocolError::Authentication(
                "SFTP needs a password or key".to_string(),
            ));
        }

        let config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let handler = KnownHostsHandler {
            host: host.clone(),
            port,
        };
        let mut session = tokio::time::timeout(
            self.connect_timeout,
            client::connect(config, (host.as_str(), port), handler),
        )
        .await
        .map_err(|_| ProtocolError::Timeout)?
        .map_err(|err| ProtocolError::Network(err.to_string()))?;

        let result = session
            .authenticate_password(user, password)
            .await
            .map_err(|err| ProtocolError::Authentication(err.to_string()))?;
        if !result.success() {
            return Err(ProtocolError::Authentication(
                "SSH password authentication was rejected".to_string(),
            ));
        }

        let channel = session
            .channel_open_session()
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|err| ProtocolError::Protocol(format!("SFTP subsystem failed: {err}")))?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(map_sftp)?;
        Ok((session, sftp, host))
    }
}

struct KnownHostsHandler {
    host: String,
    port: u16,
}

impl client::Handler for KnownHostsHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = server_public_key else {
            // Certificates are not trusted by a bare known_hosts lookup.
            return Ok(false);
        };
        // Any lookup error is a rejection, never an acceptance.
        Ok(russh::keys::check_known_hosts(&self.host, self.port, key).unwrap_or(false))
    }
}

#[async_trait]
impl ProtocolAdapter for SftpAdapter {
    fn protocol(&self) -> Protocol {
        Protocol::Sftp
    }

    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
        if target.url.scheme() != "sftp" {
            return Err(ProtocolError::Unsupported);
        }
        let path = remote_path(&target.url)?;
        let (_session, sftp, _host) = self.connect(&target.url, &target.auth).await?;
        let metadata = sftp.metadata(path.clone()).await.map_err(map_sftp)?;
        let total = metadata.size;
        let mut capabilities = Capabilities::single_stream(total.is_some());
        capabilities.random_access = true;
        capabilities.ranges = true;
        capabilities.resume = true;
        capabilities.parallel = true;
        capabilities.max_parallel_streams = Some(4);

        Ok(ResourceInfo {
            protocol: Protocol::Sftp,
            requested_url: target.url.to_string(),
            final_url: target.url.to_string(),
            file_name: file_name(&path),
            content_type: None,
            total_bytes: total,
            capabilities,
            etag: None,
            last_modified: metadata.mtime.map(|value| value.to_string()),
        })
    }

    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        if target.url.scheme() != "sftp" {
            return Err(ProtocolError::Unsupported);
        }
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        let path = remote_path(&target.url)?;
        let (session, sftp, _host) = self.connect(&target.url, &target.auth).await?;
        let mut file = sftp.open(path).await.map_err(map_sftp)?;
        if let Some(range) = range {
            file.seek(SeekFrom::Start(range.start))
                .await
                .map_err(|err| ProtocolError::Network(err.to_string()))?;
        }
        let remaining = range.map(|range| range.len());
        Ok(Box::pin(SftpDataStream {
            inner: ReaderStream::new(file),
            remaining,
            cancel,
            done: false,
            _session: session,
            _sftp: sftp,
        }))
    }
}

struct SftpDataStream {
    inner: ReaderStream<russh_sftp::client::fs::File>,
    remaining: Option<u64>,
    cancel: CancelToken,
    done: bool,
    /// Keep the SSH transport and SFTP session alive while the file streams.
    _session: client::Handle<KnownHostsHandler>,
    _sftp: SftpSession,
}

impl Stream for SftpDataStream {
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
        match Pin::new(&mut this.inner).poll_next(cx) {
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

fn map_sftp(error: russh_sftp::client::error::Error) -> ProtocolError {
    let text = error.to_string();
    if text.to_ascii_lowercase().contains("no such file") {
        ProtocolError::NotFound
    } else if text.to_ascii_lowercase().contains("permission") {
        ProtocolError::Authorization
    } else {
        ProtocolError::Protocol(text)
    }
}

fn remote_path(url: &Url) -> Result<String, ProtocolError> {
    let path = percent_decode_str(url.path())
        .decode_utf8_lossy()
        .to_string();
    if path.is_empty() || path == "/" {
        return Err(ProtocolError::Protocol(
            "SFTP URL has no file path".to_string(),
        ));
    }
    Ok(path)
}

fn file_name(path: &str) -> String {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .map(pdm_core::safe_file_name)
        .unwrap_or_else(|| "download".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_kept_absolute_and_file_name_is_safe() {
        let url = Url::parse("sftp://user:pass@example.com/srv/files/report%20final.pdf").unwrap();
        assert_eq!(remote_path(&url).unwrap(), "/srv/files/report final.pdf");
        assert_eq!(file_name("/srv/files/report final.pdf"), "report final.pdf");
        assert_eq!(file_name("/srv/files/.."), "download");
    }

    #[test]
    fn url_without_file_is_rejected() {
        let url = Url::parse("sftp://example.com/").unwrap();
        assert!(remote_path(&url).is_err());
    }
}
