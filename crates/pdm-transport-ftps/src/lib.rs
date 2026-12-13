//! Explicit FTPS (`ftps://`) adapter.
//!
//! The control channel is upgraded with `AUTH TLS` before any credential is
//! sent, and `PROT P` protects the data channel. Certificates are verified
//! against the WebPKI roots; there is no insecure fallback.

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
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::types::FileType;
use suppaftp::FtpError;
use tokio::io::AsyncRead;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use tokio_rustls::TlsConnector;
use tokio_util::io::ReaderStream;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

pub struct FtpsAdapter {
    connect_timeout: Duration,
}

impl Default for FtpsAdapter {
    fn default() -> Self {
        Self {
            connect_timeout: CONNECT_TIMEOUT,
        }
    }
}

impl FtpsAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    async fn control(
        &self,
        url: &Url,
        auth: &pdm_protocol::Auth,
    ) -> Result<AsyncRustlsFtpStream, ProtocolError> {
        let host = url
            .host_str()
            .ok_or_else(|| ProtocolError::Protocol("FTPS URL has no host".to_string()))?
            .to_string();
        let port = url.port().unwrap_or(21);
        let address = format!("{host}:{port}");

        let plain = tokio::time::timeout(
            self.connect_timeout,
            AsyncRustlsFtpStream::connect(address.as_str()),
        )
        .await
        .map_err(|_| ProtocolError::Timeout)?
        .map_err(|err| ProtocolError::Network(err.to_string()))?;

        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = AsyncRustlsConnector::from(TlsConnector::from(Arc::new(config)));

        let mut control = tokio::time::timeout(
            self.connect_timeout,
            plain.into_secure(connector, host.as_str()),
        )
        .await
        .map_err(|_| ProtocolError::Timeout)?
        .map_err(|err| ProtocolError::Protocol(format!("FTPS TLS handshake failed: {err}")))?;

        let user = match auth {
            pdm_protocol::Auth::Basic { username, .. } => username.clone(),
            _ => percent_decode_str(url.username())
                .decode_utf8_lossy()
                .into_owned(),
        };
        let user = if user.is_empty() {
            "anonymous".to_string()
        } else {
            user
        };
        let password = match auth {
            pdm_protocol::Auth::Basic { password, .. } => password.clone(),
            _ => percent_decode_str(url.password().unwrap_or("anonymous@"))
                .decode_utf8_lossy()
                .into_owned(),
        };
        control
            .login(user, password)
            .await
            .map_err(|err| ProtocolError::Authentication(err.to_string()))?;
        control
            .transfer_type(FileType::Binary)
            .await
            .map_err(|err| ProtocolError::Protocol(format!("FTPS binary mode failed: {err}")))?;
        Ok(control)
    }
}

#[async_trait]
impl ProtocolAdapter for FtpsAdapter {
    fn protocol(&self) -> Protocol {
        Protocol::Ftps
    }

    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
        if target.url.scheme() != "ftps" {
            return Err(ProtocolError::Unsupported);
        }
        let path = remote_path(&target.url)?;
        let mut control = self.control(&target.url, &target.auth).await?;
        let size = match control.size(path.as_str()).await {
            Ok(size) => Some(size as u64),
            Err(FtpError::BadResponse) => None,
            Err(err) => return Err(ProtocolError::Protocol(err.to_string())),
        };
        let modified = control
            .mdtm(path.as_str())
            .await
            .ok()
            .map(|time| time.to_string());
        let _ = control.quit().await;

        let mut capabilities = Capabilities::single_stream(size.is_some());
        capabilities.resume = true;
        capabilities.integrity_metadata = modified.is_some();

        Ok(ResourceInfo {
            protocol: Protocol::Ftps,
            requested_url: target.url.to_string(),
            final_url: target.url.to_string(),
            file_name: file_name(&path),
            content_type: None,
            total_bytes: size,
            capabilities,
            etag: None,
            last_modified: modified,
        })
    }

    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        if target.url.scheme() != "ftps" {
            return Err(ProtocolError::Unsupported);
        }
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        let path = remote_path(&target.url)?;
        let mut control = self.control(&target.url, &target.auth).await?;
        if let Some(range) = range {
            if range.end != u64::MAX {
                return Err(ProtocolError::RangeUnsupported);
            }
            if range.start > 0 {
                // suppaftp takes the resume point as `usize`. On a 32-bit
                // build (armeabi-v7a) a silent cast would truncate any file
                // offset above 4 GiB, so refuse instead of writing at the
                // wrong position.
                let offset =
                    usize::try_from(range.start).map_err(|_| ProtocolError::RangeUnsupported)?;
                control
                    .resume_transfer(offset)
                    .await
                    .map_err(|_| ProtocolError::RangeUnsupported)?;
            }
        }
        let transfer = control
            .retr_as_stream(path.as_str())
            .await
            .map_err(|err| match err {
                FtpError::BadResponse => ProtocolError::NotFound,
                other => ProtocolError::Protocol(other.to_string()),
            })?;
        let remaining = range.map(|range| range.len());
        Ok(Box::pin(FtpsDataStream {
            inner: ReaderStream::new(transfer),
            remaining,
            cancel,
            done: false,
            _control: control,
        }))
    }
}

struct FtpsDataStream<S> {
    inner: ReaderStream<S>,
    remaining: Option<u64>,
    cancel: CancelToken,
    done: bool,
    /// Keeping the control channel alive keeps the data channel open.
    _control: AsyncRustlsFtpStream,
}

impl<S> Stream for FtpsDataStream<S>
where
    S: AsyncRead + Unpin,
{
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

fn remote_path(url: &Url) -> Result<String, ProtocolError> {
    let path = percent_decode_str(url.path())
        .decode_utf8_lossy()
        .to_string();
    if path.is_empty() || path == "/" {
        return Err(ProtocolError::Protocol(
            "FTPS URL has no file path".to_string(),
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
    fn path_and_name_are_validated() {
        let url = Url::parse("ftps://user:secret@example.com/pub/report%20final.pdf").unwrap();
        assert_eq!(remote_path(&url).unwrap(), "/pub/report final.pdf");
        assert_eq!(file_name("/pub/report final.pdf"), "report final.pdf");
        assert!(remote_path(&Url::parse("ftps://example.com/").unwrap()).is_err());
    }
}
