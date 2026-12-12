//! HTTP transport adapter.
//!
//! Probe and range validation follow the same strict rules as the legacy
//! engine: a `206` must match the requested start and the advertised total,
//! and a `200` for a finite range is an error instead of a corrupt write.
//! Capabilities are computed from response headers, not from the scheme.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use futures_core::Stream;
use pdm_core::{ByteRange, CancelToken, Capabilities, Protocol, ResourceInfo};
use pdm_network::NetworkConfig;
use pdm_protocol::{validate_range, ByteStream, ProtocolAdapter, ProtocolError, TransferTarget};
use reqwest::header::{
    ACCEPT, ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::{Client, StatusCode};
use url::Url;

mod http3;

pub struct HttpAdapter {
    client: Client,
    http3: Arc<http3::Http3Support>,
}

impl HttpAdapter {
    pub fn new(config: &NetworkConfig) -> Result<Self, ProtocolError> {
        let client = pdm_network::build_http_client(config)
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        Ok(Self {
            client,
            http3: Arc::new(http3::Http3Support::default()),
        })
    }

    pub fn from_client(client: Client) -> Self {
        Self {
            client,
            http3: Arc::new(http3::Http3Support::default()),
        }
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    fn request(&self, target: &TransferTarget) -> reqwest::RequestBuilder {
        let mut request = self.client.get(target.url.clone());
        for (name, value) in &target.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        match &target.auth {
            pdm_protocol::Auth::Anonymous => {}
            pdm_protocol::Auth::Basic { username, password } => {
                request = request.basic_auth(username, Some(password));
            }
            pdm_protocol::Auth::Bearer { token } => {
                request = request.bearer_auth(token);
            }
        }
        request
    }
}

#[async_trait]
impl ProtocolAdapter for HttpAdapter {
    fn protocol(&self) -> Protocol {
        Protocol::Http
    }

    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
        if let Some(host) = target.url.host_str() {
            if target.url.scheme() == "https" && self.http3.marked(host) {
                match self.http3.inspect(target).await {
                    Ok(info) => return Ok(info),
                    Err(_) => self.http3.mark(host, false),
                }
            }
        }
        let response = self
            .request(target)
            .header(RANGE, "bytes=0-0")
            .header(ACCEPT_ENCODING, "identity")
            .header(ACCEPT, "*/*")
            .send()
            .await
            .map_err(map_reqwest)?;

        let status = response.status();
        let final_url = response.url().clone();
        let headers = response.headers().clone();
        // Only headers matter for inspection.
        drop(response);
        if final_url.scheme() == "https" {
            if let Some(host) = final_url.host_str() {
                let advertises_h3 = headers
                    .get("alt-svc")
                    .and_then(|value| value.to_str().ok())
                    .map(|value| value.to_ascii_lowercase().contains("h3"))
                    .unwrap_or(false);
                if advertises_h3 {
                    self.http3.mark(host, true);
                }
            }
        }

        let file_name = headers
            .get(CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_disposition)
            .map(|name| pdm_core::safe_file_name(&name))
            .filter(|name| !name.is_empty())
            .or_else(|| file_name_from_url(&final_url))
            .unwrap_or_else(|| "download".to_string());

        let content_range = headers
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range);
        let content_length = headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok());

        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let total = headers
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_unsatisfied_total);
            return Ok(ResourceInfo {
                protocol: Protocol::Http,
                requested_url: target.url.to_string(),
                final_url: final_url.to_string(),
                file_name,
                content_type: None,
                total_bytes: total,
                capabilities: Capabilities::single_stream(total.is_some()),
                etag: None,
                last_modified: None,
            });
        }

        if !status.is_success() {
            return Err(status_error(&status, &headers));
        }

        let partial = status == StatusCode::PARTIAL_CONTENT;
        let accept_ranges = headers
            .get(ACCEPT_RANGES)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.to_ascii_lowercase().contains("bytes"))
            .unwrap_or(false);
        let identity = headers
            .get(CONTENT_ENCODING)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().eq_ignore_ascii_case("identity"))
            .unwrap_or(true);

        let total_bytes = if partial {
            content_range
                .and_then(|range| range.total)
                .or(content_length)
        } else {
            content_length
        };
        let etag = headers
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let last_modified = headers
            .get(LAST_MODIFIED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);

        let mut capabilities = Capabilities::single_stream(total_bytes.is_some());
        // A 206 proves ranges. Accept-Ranges: bytes is accepted for a 200,
        // which is how most static servers answer a zero-length probe.
        if identity && (partial || accept_ranges) {
            capabilities = capabilities.with_ranges(None);
        }
        capabilities.integrity_metadata = etag.is_some() || last_modified.is_some();

        Ok(ResourceInfo {
            protocol: Protocol::Http,
            requested_url: target.url.to_string(),
            final_url: final_url.to_string(),
            file_name,
            content_type: headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
            total_bytes,
            capabilities,
            etag,
            last_modified,
        })
    }

    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        let requested = match range {
            Some(range) => Some(validate_range(range, None)?),
            None => None,
        };
        if let Some(host) = target.url.host_str() {
            if target.url.scheme() == "https" && self.http3.marked(host) {
                match self.http3.open(target, requested, cancel.clone()).await {
                    Ok(stream) => return Ok(stream),
                    Err(_) => self.http3.mark(host, false),
                }
            }
        }
        let mut request = self.request(target).header(ACCEPT_ENCODING, "identity");
        if let Some(range) = requested {
            request = request.header(RANGE, format!("bytes={}-{}", range.start, range.end));
        }
        let response = request.send().await.map_err(map_reqwest)?;
        let status = response.status();
        if !status.is_success() {
            return Err(status_error(&status, response.headers()));
        }

        if let Some(range) = requested {
            if status != StatusCode::PARTIAL_CONTENT {
                return Err(ProtocolError::RangeUnsupported);
            }
            let content_range = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_content_range)
                .ok_or_else(|| {
                    ProtocolError::RangeInvalid("missing Content-Range header".to_string())
                })?;
            if content_range.start != range.start {
                return Err(ProtocolError::RangeInvalid(format!(
                    "asked for start {}, got {}",
                    range.start, content_range.start
                )));
            }
            if content_range.end > range.end {
                return Err(ProtocolError::RangeInvalid(
                    "server returned more bytes than requested".to_string(),
                ));
            }
        }

        let inner: Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send>> =
            Box::pin(response.bytes_stream());
        Ok(Box::pin(ResponseStream {
            inner,
            cancel,
            done: false,
            buf: BytesMut::new(),
            pending_err: None,
        }))
    }
}

/// Deliver response bytes in ~256 KiB slices instead of hyper's small
/// reads: far fewer poll/wakeup cycles and writes in the manager for the
/// same throughput. Buffered data flushes immediately whenever the inner
/// stream would block, so progress latency never suffers.
const COALESCE_BYTES: usize = 256 * 1024;

struct ResponseStream {
    inner: Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send>>,
    cancel: CancelToken,
    done: bool,
    buf: BytesMut,
    pending_err: Option<ProtocolError>,
}

impl Stream for ResponseStream {
    type Item = Result<Bytes, ProtocolError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.done {
            if let Some(err) = this.pending_err.take() {
                return Poll::Ready(Some(Err(err)));
            }
            return Poll::Ready(None);
        }
        if this.cancel.is_cancelled() {
            this.done = true;
            this.buf.clear();
            this.pending_err = None;
            return Poll::Ready(Some(Err(ProtocolError::Canceled)));
        }
        loop {
            if this.buf.len() >= COALESCE_BYTES {
                return Poll::Ready(Some(Ok(this.buf.split().freeze())));
            }
            match this.inner.as_mut().poll_next(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    this.buf.extend_from_slice(&bytes);
                }
                Poll::Ready(Some(Err(err))) => {
                    this.done = true;
                    if this.buf.is_empty() {
                        return Poll::Ready(Some(Err(map_reqwest(err))));
                    }
                    this.pending_err = Some(map_reqwest(err));
                    return Poll::Ready(Some(Ok(this.buf.split().freeze())));
                }
                Poll::Ready(None) => {
                    this.done = true;
                    if this.buf.is_empty() {
                        return Poll::Ready(None);
                    }
                    return Poll::Ready(Some(Ok(this.buf.split().freeze())));
                }
                Poll::Pending => {
                    if this.buf.is_empty() {
                        return Poll::Pending;
                    }
                    return Poll::Ready(Some(Ok(this.buf.split().freeze())));
                }
            }
        }
    }
}

fn map_reqwest(error: reqwest::Error) -> ProtocolError {
    if error.is_timeout() {
        ProtocolError::Timeout
    } else {
        ProtocolError::Network(error.to_string())
    }
}

fn status_error(status: &StatusCode, headers: &reqwest::header::HeaderMap) -> ProtocolError {
    match status.as_u16() {
        401 => ProtocolError::Authentication("HTTP 401".to_string()),
        403 => ProtocolError::Authorization,
        404 | 410 => ProtocolError::NotFound,
        416 => ProtocolError::RangeUnsupported,
        429 => ProtocolError::RateLimited {
            retry_after: headers
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs),
        },
        code if (500..600).contains(&code) => {
            ProtocolError::Network(format!("server error HTTP {code}"))
        }
        code => ProtocolError::Protocol(format!("unexpected HTTP status {code}")),
    }
}

#[derive(Debug, Clone, Copy)]
struct ParsedRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

fn parse_content_range(value: &str) -> Option<ParsedRange> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.trim().split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = match total.trim() {
        "*" => None,
        raw => Some(raw.parse::<u64>().ok()?),
    };
    Some(ParsedRange { start, end, total })
}

fn parse_unsatisfied_total(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    if range.trim() != "*" {
        return None;
    }
    total.trim().parse::<u64>().ok()
}

fn parse_content_disposition(value: &str) -> Option<String> {
    for part in value.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename*=") {
            let rest = rest.trim().trim_matches('"');
            let name = rest.rsplit('\'').next().unwrap_or(rest);
            if !name.trim().is_empty() {
                return Some(percent_decode(name));
            }
        }
    }
    for part in value.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename=") {
            let name = rest.trim().trim_matches('"');
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&input[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn file_name_from_url(url: &Url) -> Option<String> {
    let segment = url
        .path_segments()?
        .rev()
        .find(|segment| !segment.is_empty())?;
    let name = pdm_core::safe_file_name(&percent_decode(segment));
    if name.is_empty() || name == "download" {
        None
    } else {
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const BODY: &[u8] = b"0123456789";

    async fn serve(ignore_range: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = vec![0u8; 4096];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let range = request.lines().find_map(|line| {
                    line.strip_prefix("Range: ")
                        .or_else(|| line.strip_prefix("range: "))
                        .and_then(|value| value.trim().strip_prefix("bytes="))
                        .and_then(|value| value.split_once('-'))
                        .and_then(|(start, end)| {
                            Some((start.parse::<u64>().ok()?, end.parse::<u64>().ok()?))
                        })
                });
                let response = match (ignore_range, range) {
                    (false, Some((start, end))) => {
                        let start = (start as usize).min(BODY.len());
                        let end = (end as usize).min(BODY.len() - 1);
                        let body = &BODY[start..=end];
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\n\r\n",
                            start,
                            end,
                            BODY.len(),
                            body.len()
                        )
                        .into_bytes()
                        .into_iter()
                        .chain(body.iter().copied())
                        .collect::<Vec<u8>>()
                    }
                    _ => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\n\r\n",
                        BODY.len()
                    )
                    .into_bytes()
                    .into_iter()
                    .chain(BODY.iter().copied())
                    .collect::<Vec<u8>>(),
                };
                let _ = socket.write_all(&response).await;
            }
        });
        format!("http://{address}/file.bin")
    }

    fn adapter() -> HttpAdapter {
        HttpAdapter::new(&NetworkConfig::default()).unwrap()
    }

    #[tokio::test]
    async fn inspect_reports_observed_capabilities() {
        let url = serve(false).await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let info = adapter().inspect(&target).await.unwrap();
        assert_eq!(info.total_bytes, Some(10));
        assert_eq!(info.etag.as_deref(), Some("\"v1\""));
        assert!(info.capabilities.ranges);
        assert!(info.capabilities.resume);
        assert!(info.capabilities.parallel);
        assert_eq!(info.capabilities.parallel_streams(8), 8);
    }

    #[tokio::test]
    async fn open_reads_the_requested_range() {
        let url = serve(false).await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let mut stream = adapter()
            .open(&target, ByteRange::new(2, 5), CancelToken::new())
            .await
            .unwrap();
        use futures_util::StreamExt;
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(bytes, b"2345");
    }

    #[tokio::test]
    async fn ignored_range_is_an_error() {
        let url = serve(true).await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let error = adapter()
            .open(&target, ByteRange::new(0, 3), CancelToken::new())
            .await
            .err()
            .expect("range must be rejected");
        assert!(matches!(error, ProtocolError::RangeUnsupported));
    }

    #[tokio::test]
    async fn cancel_token_stops_the_stream() {
        let url = serve(false).await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let cancel = CancelToken::new();
        let mut stream = adapter()
            .open(&target, ByteRange::new(0, 9), cancel.clone())
            .await
            .unwrap();
        cancel.cancel();
        use futures_util::StreamExt;
        let item = stream.next().await.unwrap();
        assert!(matches!(item, Err(ProtocolError::Canceled)));
    }
}
