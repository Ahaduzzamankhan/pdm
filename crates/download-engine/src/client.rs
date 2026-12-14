//! HTTP probing and header parsing.
//!
//! The probe answers three questions before a byte is written to disk: what is
//! the real filename, how large is the resource, and can it be fetched in
//! parallel ranges. Servers are never trusted beyond what they advertise.

use std::time::Duration;

use reqwest::header::{
    ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE,
};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{EngineError, Result};
use crate::resume::sanitize_file_name;

#[derive(Debug, Clone)]
pub struct HttpClientConfig {
    pub user_agent: String,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    /// Idle sockets kept per host so a retry or the next segment reuses a
    /// warm connection instead of a new TCP (and TLS) handshake.
    pub pool_max_idle_per_host: usize,
    pub pool_idle_timeout: Duration,
    /// TCP keep-alive probes catch half-open sockets from NAT or a dropped
    /// Wi-Fi link instead of waiting for a read timeout.
    pub tcp_keepalive: Duration,
    /// Optional proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`)
    /// applied to every request; invalid values are ignored with a warning.
    pub proxy: Option<String>,
}

impl Default for HttpClientConfig {
    fn default() -> Self {
        Self {
            user_agent: "PDM/0.1 (Windows 10.0; Win64; x64)".to_string(),
            connect_timeout: Duration::from_secs(15),
            // A server may legitimately pause between body chunks (large
            // ranges, overloaded CDN edge). 30 s cut healthy transfers; a
            // truly dead socket is still caught by the 30 s TCP keep-alive.
            read_timeout: Duration::from_secs(120),
            pool_max_idle_per_host: 64,
            pool_idle_timeout: Duration::from_secs(90),
            tcp_keepalive: Duration::from_secs(30),
            proxy: None,
        }
    }
}

/// Parse `Retry-After` as either delta-seconds or an HTTP date.
pub fn parse_retry_after(value: &str) -> Option<u64> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds.min(3600));
    }
    let when = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    let delta = when.with_timezone(&chrono::Utc) - chrono::Utc::now();
    let seconds = delta.num_seconds();
    if seconds <= 0 {
        Some(0)
    } else {
        Some((seconds as u64).min(3600))
    }
}

/// Everything the engine learned about a remote resource.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProbe {
    pub requested_url: String,
    pub final_url: String,
    pub file_name: String,
    pub content_type: Option<String>,
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl RemoteProbe {
    /// Protocol-neutral capabilities derived from what the server proved.
    pub fn capabilities(&self) -> pdm_core::Capabilities {
        let mut capabilities = pdm_core::Capabilities::single_stream(self.total_bytes.is_some());
        if self.supports_ranges {
            capabilities = capabilities.with_ranges(None);
        }
        capabilities.integrity_metadata = self.etag.is_some() || self.last_modified.is_some();
        capabilities
    }
}

impl HttpClientConfig {
    /// Shared network settings for the protocol adapters. The transport
    /// keeps HTTP/1.1 for parallel ranges until benchmarks prove otherwise.
    pub fn network_config(&self) -> pdm_network::NetworkConfig {
        pdm_network::NetworkConfig {
            user_agent: self.user_agent.clone(),
            connect_timeout: self.connect_timeout,
            read_timeout: self.read_timeout,
            pool_max_idle_per_host: self.pool_max_idle_per_host,
            pool_idle_timeout: self.pool_idle_timeout,
            tcp_keepalive: self.tcp_keepalive,
            proxy: self.proxy.clone(),
            // The adapter path negotiates HTTP/2 through ALPN; the legacy
            // segmented client still forces HTTP/1.1 for parallel sockets.
            force_http1: false,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

/// Parse `Content-Range: bytes 0-99/1234` (total may be `*`).
pub fn parse_content_range(value: &str) -> Option<ContentRange> {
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
    Some(ContentRange { start, end, total })
}

/// Parse the total size from an unsatisfied range (`bytes *​/1234`).
pub fn parse_unsatisfied_total(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    if range.trim() != "*" {
        return None;
    }
    total.trim().parse::<u64>().ok()
}

/// Extract a filename from `Content-Disposition`, preferring RFC 5987 form.
pub fn parse_content_disposition(value: &str) -> Option<String> {
    for part in value.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename*=") {
            let rest = rest.trim().trim_matches('"');
            // Ext-value: charset'lang'percent-encoded
            let name = rest.rsplit('\'').next().unwrap_or(rest);
            let decoded = percent_decode(name);
            if !decoded.trim().is_empty() {
                return Some(decoded);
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

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &input[i + 1..i + 3];
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Last path segment of the final URL, decoded and sanitized.
pub fn file_name_from_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let segment = parsed
        .path_segments()?
        .rev()
        .find(|segment| !segment.is_empty())?;
    let decoded = percent_decode(segment);
    let name = sanitize_file_name(&decoded);
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
}

impl HttpClient {
    pub fn new(config: &HttpClientConfig) -> Result<Self> {
        let mut builder = Client::builder()
            // Segmented downloads need one TCP connection per range request.
            // HTTP/2 would multiplex them onto a single connection, putting
            // every stream behind the same per-connection server throttle —
            // exactly the browser's speed. HTTP/1.1 keeps ranges parallel
            // on separate connections (the IDM model).
            .http1_only()
            .user_agent(config.user_agent.clone())
            .connect_timeout(config.connect_timeout)
            .read_timeout(config.read_timeout)
            .pool_max_idle_per_host(config.pool_max_idle_per_host)
            .pool_idle_timeout(config.pool_idle_timeout)
            .tcp_keepalive(Some(config.tcp_keepalive))
            .tcp_nodelay(true)
            .redirect(reqwest::redirect::Policy::limited(10));
        if let Some(proxy_url) = config.proxy.as_deref().filter(|v| !v.trim().is_empty()) {
            match reqwest::Proxy::all(proxy_url) {
                Ok(proxy) => builder = builder.proxy(proxy),
                Err(err) => {
                    tracing::warn!(proxy = %proxy_url, error = %err, "ignoring invalid proxy");
                }
            }
        }
        let client = builder.build()?;
        Ok(Self { client })
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.client.get(url)
    }

    /// Inspect a URL with a one-byte range request. The body is never consumed.
    pub async fn probe(&self, raw_url: &str) -> Result<RemoteProbe> {
        self.probe_with_headers(raw_url, &[]).await
    }

    /// Probe with extra request headers (e.g. Cookie/Referer captured by a
    /// browser extension for signed-in download links).
    pub async fn probe_with_headers(
        &self,
        raw_url: &str,
        extra_headers: &[(String, String)],
    ) -> Result<RemoteProbe> {
        let parsed = Url::parse(raw_url).map_err(|_| EngineError::Url(raw_url.to_string()))?;
        match parsed.scheme() {
            "http" | "https" => {}
            other => return Err(EngineError::UnsupportedScheme(other.to_string())),
        }
        if parsed.host_str().is_none() {
            return Err(EngineError::Url(raw_url.to_string()));
        }

        let mut builder = self
            .client
            .get(parsed.clone())
            .header(RANGE, "bytes=0-0")
            .header(ACCEPT_ENCODING, "identity")
            .header(reqwest::header::ACCEPT, "*/*");
        for (name, value) in extra_headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let response = builder.send().await?;

        let status = response.status();
        let final_url = response.url().to_string();
        let headers = response.headers().clone();
        // The response body is intentionally dropped: only headers matter here
        // and a dropped response aborts the transfer instead of downloading it.
        drop(response);

        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let total = headers
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_unsatisfied_total);
            return Ok(RemoteProbe {
                requested_url: raw_url.to_string(),
                final_url: final_url.clone(),
                file_name: file_name_from_url(&final_url).unwrap_or_else(|| "download".into()),
                content_type: None,
                total_bytes: total,
                supports_ranges: false,
                etag: None,
                last_modified: None,
            });
        }

        if !status.is_success() {
            return Err(EngineError::Http {
                status: status.as_u16(),
                url: final_url,
            });
        }

        let accept_ranges = headers
            .get(ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_ascii_lowercase().contains("bytes"))
            .unwrap_or(false);
        let content_range = headers
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range);
        let content_length = headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());

        let partial = status == StatusCode::PARTIAL_CONTENT;
        let total_bytes = if partial {
            content_range
                .and_then(|range| range.total)
                .or(content_length)
        } else {
            content_length
        };

        // A compressed body has no stable byte offsets: ranges and resume are
        // unsafe. Fall back to one stream when the server ignored identity.
        let identity = headers
            .get(CONTENT_ENCODING)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().eq_ignore_ascii_case("identity"))
            .unwrap_or(true);

        let file_name = headers
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_disposition)
            .map(|name| sanitize_file_name(&name))
            .filter(|name| !name.is_empty())
            .or_else(|| file_name_from_url(&final_url))
            .unwrap_or_else(|| "download".to_string());

        Ok(RemoteProbe {
            requested_url: raw_url.to_string(),
            final_url,
            file_name,
            content_type: headers
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string()),
            total_bytes,
            // A 206 proves range support. `Accept-Ranges: bytes` is trusted for
            // 200 responses, which is how most static file servers answer a
            // zero-length range probe.
            supports_ranges: identity && (partial || accept_ranges),
            etag: headers
                .get(ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string()),
            last_modified: headers
                .get(LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_follow_the_probe() {
        let probe = RemoteProbe {
            requested_url: "https://example.com/file".to_string(),
            final_url: "https://example.com/file".to_string(),
            file_name: "file".to_string(),
            content_type: None,
            total_bytes: Some(100),
            supports_ranges: true,
            etag: Some("\"v1\"".to_string()),
            last_modified: None,
        };
        let capabilities = probe.capabilities();
        assert!(capabilities.known_length);
        assert!(capabilities.ranges);
        assert!(capabilities.resume);
        assert!(capabilities.parallel);
        assert!(capabilities.integrity_metadata);
    }

    #[test]
    fn parses_content_range_with_total() {
        let range = parse_content_range("bytes 0-99/1234").unwrap();
        assert_eq!(range.start, 0);
        assert_eq!(range.end, 99);
        assert_eq!(range.total, Some(1234));
    }

    #[test]
    fn parses_content_range_without_total() {
        let range = parse_content_range("bytes 100-199/*").unwrap();
        assert_eq!(range.start, 100);
        assert_eq!(range.total, None);
    }

    #[test]
    fn rejects_malformed_ranges() {
        assert!(parse_content_range("bytes 10-5/100").is_none());
        assert!(parse_content_range("garbage").is_none());
    }

    #[test]
    fn parses_unsatisfied_total() {
        assert_eq!(parse_unsatisfied_total("bytes */42"), Some(42));
    }

    #[test]
    fn parses_retry_after_seconds() {
        assert_eq!(parse_retry_after("7"), Some(7));
        assert_eq!(parse_retry_after(" 0 "), Some(0));
        assert_eq!(parse_retry_after("not a delay"), None);
    }

    #[test]
    fn prefers_rfc5987_content_disposition() {
        let value = "attachment; filename=\"fallback.bin\"; filename*=UTF-8''report%20final.pdf";
        assert_eq!(
            parse_content_disposition(value).as_deref(),
            Some("report final.pdf")
        );
    }

    #[test]
    fn falls_back_to_plain_content_disposition() {
        let value = "attachment; filename=\"plain.zip\"";
        assert_eq!(
            parse_content_disposition(value).as_deref(),
            Some("plain.zip")
        );
    }

    #[test]
    fn decodes_and_sanitizes_url_file_names() {
        assert_eq!(
            file_name_from_url("https://example.com/files/Report%20Q3.pdf?token=1").as_deref(),
            Some("Report Q3.pdf")
        );
        assert_eq!(
            file_name_from_url("https://example.com/a/Bad:Name.zip?token=1").as_deref(),
            Some("Bad_Name.zip")
        );
        assert_eq!(file_name_from_url("https://example.com/"), None);
    }
}
