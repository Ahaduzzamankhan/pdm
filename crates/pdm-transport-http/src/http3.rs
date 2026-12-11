//! HTTP/3 client over QUIC.
//!
//! Used when a server advertised `Alt-Svc: h3` on an earlier HTTP response.
//! Every call has a deadline; a failed QUIC attempt makes the caller fall
//! back to the TCP client and marks the host as HTTP/3-unavailable.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{Buf, Bytes};
use pdm_core::{ByteRange, Capabilities, Protocol, ResourceInfo};
use pdm_protocol::{ByteStream, ProtocolError, TransferTarget};
use quinn::crypto::rustls::QuicClientConfig;
use rustls::{ClientConfig, RootCertStore};
use tokio_stream::wrappers::ReceiverStream;

use crate::{file_name_from_url, parse_content_disposition, parse_content_range, status_error};

const H3_TIMEOUT: Duration = Duration::from_secs(6);

/// Per-host memory of an `Alt-Svc: h3` advertisement.
#[derive(Default)]
pub(crate) struct Http3Support {
    hosts: Mutex<HashMap<String, bool>>,
}

impl Http3Support {
    pub(crate) fn marked(&self, host: &str) -> bool {
        self.hosts
            .lock()
            .expect("http3 host map poisoned")
            .get(host)
            .copied()
            .unwrap_or(false)
    }

    pub(crate) fn mark(&self, host: &str, enabled: bool) {
        self.hosts
            .lock()
            .expect("http3 host map poisoned")
            .insert(host.to_string(), enabled);
    }

    pub(crate) async fn inspect(
        &self,
        target: &TransferTarget,
    ) -> Result<ResourceInfo, ProtocolError> {
        let (response, _stream) = request(target, Some(ByteRange { start: 0, end: 0 })).await?;
        let status = response.status();
        let headers = response.headers().clone();
        let total = headers
            .get("content-range")
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range)
            .and_then(|range| range.total)
            .or_else(|| {
                headers
                    .get("content-length")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse::<u64>().ok())
            });
        let partial = status.as_u16() == 206;
        let accept_ranges = headers
            .get("accept-ranges")
            .and_then(|value| value.to_str().ok())
            .map(|value| value.to_ascii_lowercase().contains("bytes"))
            .unwrap_or(false);
        if !status.is_success() && status.as_u16() != 416 {
            return Err(status_error(&status, &headers));
        }
        let file_name = headers
            .get("content-disposition")
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_disposition)
            .map(|name| pdm_core::safe_file_name(name.as_str()))
            .filter(|name| !name.is_empty())
            .or_else(|| file_name_from_url(&target.url))
            .unwrap_or_else(|| "download".to_string());
        let mut capabilities = Capabilities::single_stream(total.is_some());
        if partial || accept_ranges {
            capabilities = capabilities.with_ranges(None);
        }
        Ok(ResourceInfo {
            protocol: Protocol::Http,
            requested_url: target.url.to_string(),
            final_url: target.url.to_string(),
            file_name,
            content_type: headers
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
            total_bytes: total,
            capabilities,
            etag: headers
                .get("etag")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
            last_modified: headers
                .get("last-modified")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
        })
    }

    pub(crate) async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: pdm_core::CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        let (response, mut stream) = request(target, range).await?;
        let status = response.status().as_u16();
        if status == 200 && range.is_some_and(|range| range.end != u64::MAX) {
            return Err(ProtocolError::RangeUnsupported);
        }
        if !(200..300).contains(&status) {
            return Err(ProtocolError::Protocol(format!(
                "HTTP/3 request failed with status {status}"
            )));
        }
        if let Some(range) = range {
            if status == 206 {
                let content_range = response
                    .headers()
                    .get("content-range")
                    .and_then(|value| value.to_str().ok())
                    .and_then(parse_content_range)
                    .ok_or_else(|| {
                        ProtocolError::RangeInvalid(
                            "206 response without a valid Content-Range".to_string(),
                        )
                    })?;
                if content_range.start != range.start {
                    return Err(ProtocolError::RangeInvalid(format!(
                        "content-range starts at {} instead of {}",
                        content_range.start, range.start
                    )));
                }
                if content_range.end > range.end {
                    return Err(ProtocolError::RangeInvalid(
                        "server returned more bytes than requested".to_string(),
                    ));
                }
            } else if range.end != u64::MAX {
                return Err(ProtocolError::RangeUnsupported);
            }
        }
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            loop {
                if cancel.is_cancelled() {
                    let _ = tx.send(Err(ProtocolError::Canceled)).await;
                    break;
                }
                match stream.recv_data().await {
                    Ok(Some(mut chunk)) => {
                        let len = chunk.remaining();
                        let bytes = chunk.copy_to_bytes(len);
                        if tx.send(Ok(bytes)).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = tx.send(Err(ProtocolError::Network(err.to_string()))).await;
                        break;
                    }
                }
            }
        });
        Ok(Box::pin(ReceiverStream::new(rx)))
    }
}

type H3Response = h3::client::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>;

async fn request(
    target: &TransferTarget,
    range: Option<ByteRange>,
) -> Result<(http::Response<()>, H3Response), ProtocolError> {
    let url = &target.url;
    if url.scheme() != "https" {
        return Err(ProtocolError::Unsupported);
    }
    let host = url
        .host_str()
        .ok_or_else(|| ProtocolError::Protocol("URL has no host".to_string()))?;
    let port = url.port_or_known_default().unwrap_or(443);
    let connect = async {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let mut tls = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        tls.alpn_protocols = vec![b"h3".to_vec()];
        let crypto = QuicClientConfig::try_from(tls)
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        let mut client_config = quinn::ClientConfig::new(Arc::new(crypto));
        client_config.transport_config(Arc::new(quinn::TransportConfig::default()));
        let mut endpoint = quinn::Endpoint::client(SocketAddr::from(([0, 0, 0, 0], 0)))
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        endpoint.set_default_client_config(client_config);
        let address = resolve(host, port).await?;
        let connection = endpoint
            .connect(address, host)
            .map_err(|err| ProtocolError::Network(err.to_string()))?
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        let (mut driver, mut sender) = h3::client::new(h3_quinn::Connection::new(connection))
            .await
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        tokio::spawn(async move {
            // Keep the UDP endpoint alive for the whole connection.
            let _endpoint = endpoint;
            let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
        });

        let mut builder = http::Request::builder()
            .method(http::Method::GET)
            .uri(url.as_str());
        builder = builder.header("accept-encoding", "identity");
        builder = builder.header("accept", "*/*");
        if let Some(range) = range {
            let end = if range.end == u64::MAX {
                String::new()
            } else {
                range.end.to_string()
            };
            builder = builder.header("range", format!("bytes={}-{}", range.start, end));
        }
        for (name, value) in &target.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        match &target.auth {
            pdm_protocol::Auth::Anonymous => {}
            pdm_protocol::Auth::Basic { username, password } => {
                use base64::Engine as _;
                let token = base64::engine::general_purpose::STANDARD
                    .encode(format!("{username}:{password}"));
                builder = builder.header("authorization", format!("Basic {token}"));
            }
            pdm_protocol::Auth::Bearer { token } => {
                builder = builder.header("authorization", format!("Bearer {token}"));
            }
        }
        let request = builder
            .body(())
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        let mut stream = sender
            .send_request(request)
            .await
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        stream
            .finish()
            .await
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        let response = stream
            .recv_response()
            .await
            .map_err(|err| ProtocolError::Protocol(err.to_string()))?;
        Ok((response, stream))
    };
    tokio::time::timeout(H3_TIMEOUT, connect)
        .await
        .map_err(|_| ProtocolError::Timeout)?
}

async fn resolve(host: &str, port: u16) -> Result<SocketAddr, ProtocolError> {
    let mut addresses = tokio::net::lookup_host((host, port))
        .await
        .map_err(|err| ProtocolError::Network(err.to_string()))?;
    addresses
        .next()
        .ok_or_else(|| ProtocolError::Network("host has no address".to_string()))
}
