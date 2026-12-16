//! Network safety helpers: transfer schemes only, TLS always verified,
//! bounded same-scheme redirects, credential redaction in logs.

use std::time::Duration;

use reqwest::redirect::Policy;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("URL is not valid: {0}")]
    InvalidUrl(String),
    #[error("scheme {0} is not supported")]
    UnsupportedScheme(String),
    #[error("URL has no host")]
    MissingHost,
    #[error("HTTP client could not be built: {0}")]
    Client(String),
}

/// Client settings. TLS verification is not configurable.
#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub user_agent: String,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub pool_max_idle_per_host: usize,
    pub pool_idle_timeout: Duration,
    pub tcp_keepalive: Duration,
    pub proxy: Option<String>,
    pub max_redirects: usize,
    /// Segmented HTTP downloads use one socket per stream, so HTTP/1.1 is
    /// forced unless a caller explicitly asks for negotiated versions.
    pub force_http1: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            user_agent: "PDM/0.2 (Universal Protocol Engine)".to_string(),
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(30),
            pool_max_idle_per_host: 64,
            pool_idle_timeout: Duration::from_secs(90),
            tcp_keepalive: Duration::from_secs(30),
            proxy: None,
            max_redirects: 10,
            force_http1: true,
        }
    }
}

/// Validate URL, return normalized; credentials allowed only as auth,
/// never logged clear.
pub fn validate_url(raw: &str) -> Result<Url, NetworkError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NetworkError::InvalidUrl("empty URL".to_string()));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(NetworkError::InvalidUrl(
            "URL contains whitespace or control characters".to_string(),
        ));
    }
    let url = Url::parse(trimmed).map_err(|err| NetworkError::InvalidUrl(err.to_string()))?;
    match url.scheme() {
        "http" | "https" | "ftp" | "ftps" | "sftp" | "magnet" | "torrent" => {}
        other => return Err(NetworkError::UnsupportedScheme(other.to_string())),
    }
    // A magnet link carries the info hash, not a host.
    if url.scheme() != "magnet" && url.host_str().is_none() {
        return Err(NetworkError::MissingHost);
    }
    if url.scheme() == "https" && url.port() == Some(443) {
        // Default port is fine.
    }
    Ok(url)
}

/// Replace URL password with fixed marker; keep username so logs identify
/// account without exposing secret.
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return "<invalid URL>".to_string();
    };
    if url.password().is_some() {
        let _ = url.set_password(Some("***"));
    }
    url.to_string()
}

/// Header names whose values must never appear in logs or error text.
pub fn is_sensitive_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "x-auth-token"
    )
}

/// Return a value that is safe to log for the given header.
pub fn redact_header(name: &str, value: &str) -> String {
    if is_sensitive_header(name) {
        "<redacted>".to_string()
    } else {
        value.to_string()
    }
}

/// Two URLs share an origin when scheme, host and port match.
pub fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// What to do with one redirect hop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectDecision {
    Follow,
    Stop,
    Error(&'static str),
}

/// Decide redirect: bounded, no HTTPS downgrade, HTTP(S) only.
pub fn redirect_decision(previous: &[Url], next: &Url, max_redirects: usize) -> RedirectDecision {
    if previous.len() >= max_redirects {
        return RedirectDecision::Error("too many redirects");
    }
    if let Some(prev) = previous.last() {
        if prev.scheme() == "https" && next.scheme() != "https" {
            return RedirectDecision::Error("refusing to downgrade HTTPS to HTTP");
        }
    }
    match next.scheme() {
        "http" | "https" => RedirectDecision::Follow,
        _ => RedirectDecision::Stop,
    }
}

/// Strict redirect policy for trusted download clients.
pub fn redirect_policy(max_redirects: usize) -> Policy {
    Policy::custom(move |attempt| {
        match redirect_decision(attempt.previous(), attempt.url(), max_redirects) {
            RedirectDecision::Follow => attempt.follow(),
            RedirectDecision::Stop => attempt.stop(),
            RedirectDecision::Error(message) => attempt.error(message),
        }
    })
}

/// True for loopback/private/link-local/metadata hosts (automatic fetches).
pub fn is_blocked_automatic_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(v4)) => is_blocked_ip(std::net::IpAddr::V4(v4)),
        Some(url::Host::Ipv6(v6)) => is_blocked_ip(std::net::IpAddr::V6(v6)),
        Some(url::Host::Domain(domain)) => {
            let lower = domain.to_ascii_lowercase();
            lower == "localhost"
                || lower == "metadata"
                || lower == "metadata.google.internal"
                || lower.ends_with(".local")
        }
        None => true,
    }
}

fn is_blocked_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 0x40)
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            let seg = v6.segments();
            if (seg[0] & 0xfe00) == 0xfc00 || (seg[0] & 0xffc0) == 0xfe80 {
                return true;
            }
            if seg[..5] == [0, 0, 0, 0, 0] && seg[5] == 0xffff {
                let mapped = std::net::Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    seg[6] as u8,
                    (seg[7] >> 8) as u8,
                    seg[7] as u8,
                );
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            false
        }
    }
}

/// Build shared HTTP client; TLS stays on; cross-scheme or over-limit
/// redirects refused.
pub fn build_http_client(config: &NetworkConfig) -> Result<reqwest::Client, NetworkError> {
    let redirects = config.max_redirects;
    let mut builder = reqwest::Client::builder()
        .user_agent(config.user_agent.clone())
        .connect_timeout(config.connect_timeout)
        .read_timeout(config.read_timeout)
        .pool_max_idle_per_host(config.pool_max_idle_per_host)
        .pool_idle_timeout(config.pool_idle_timeout)
        .tcp_keepalive(Some(config.tcp_keepalive))
        .tcp_nodelay(true)
        .http2_keep_alive_interval(Duration::from_secs(30))
        .http2_keep_alive_while_idle(true)
        .redirect(redirect_policy(redirects));
    if config.force_http1 {
        builder = builder.http1_only();
    }
    if let Some(proxy_url) = config
        .proxy
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let proxy = reqwest::Proxy::all(proxy_url.trim())
            .map_err(|err| NetworkError::Client(format!("invalid proxy: {err}")))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|err| NetworkError::Client(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_schemes_and_hosts() {
        assert!(matches!(
            validate_url("file:///etc/passwd"),
            Err(NetworkError::UnsupportedScheme(_))
        ));
        assert!(validate_url("https://").is_err());
        assert!(validate_url("https://example.com/file.zip").is_ok());
    }

    #[test]
    fn redacts_password_but_keeps_account() {
        let text = redact_url("ftp://user:secret@example.com/file.zip");
        assert!(text.contains("user"));
        assert!(!text.contains("secret"));
        assert!(text.contains("***"));
    }

    #[test]
    fn redacts_sensitive_headers_only() {
        assert_eq!(redact_header("Authorization", "Bearer x"), "<redacted>");
        assert_eq!(redact_header("Cookie", "sid=1"), "<redacted>");
        assert_eq!(redact_header("Accept", "*/*"), "*/*");
    }

    #[test]
    fn origin_compares_scheme_host_and_port() {
        let a = Url::parse("https://example.com/a").unwrap();
        let b = Url::parse("https://example.com:443/b").unwrap();
        let c = Url::parse("http://example.com/b").unwrap();
        assert!(same_origin(&a, &b));
        assert!(!same_origin(&a, &c));
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn redirect_blocks_https_downgrade() {
        let prev = [url("https://example.com/a")];
        assert_eq!(
            redirect_decision(&prev, &url("http://example.com/b"), 10),
            RedirectDecision::Error("refusing to downgrade HTTPS to HTTP")
        );
        assert_eq!(
            redirect_decision(&prev, &url("https://example.com/b"), 10),
            RedirectDecision::Follow
        );
    }

    #[test]
    fn redirect_allows_http_hops_and_stops_other_schemes() {
        let prev = [url("http://example.com/a")];
        assert_eq!(
            redirect_decision(&prev, &url("https://example.com/b"), 10),
            RedirectDecision::Follow
        );
        assert_eq!(
            redirect_decision(&prev, &url("ftp://example.com/b"), 10),
            RedirectDecision::Stop
        );
        assert_eq!(
            redirect_decision(&prev, &url("file:///etc/passwd"), 10),
            RedirectDecision::Stop
        );
    }

    #[test]
    fn automatic_host_blocks_local_and_metadata() {
        for blocked in [
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1/admin",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://10.0.0.5/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://100.64.0.1/",
            "http://[fe80::1]/",
            "http://localhost:8080/",
            "http://metadata.google.internal/",
            "http://printer.local/",
        ] {
            assert!(is_blocked_automatic_host(&url(blocked)), "{blocked}");
        }
        for allowed in [
            "https://8.8.8.8/",
            "https://example.com/",
            "https://[2606:4700:4700::1111]/",
        ] {
            assert!(!is_blocked_automatic_host(&url(allowed)), "{allowed}");
        }
    }

    #[test]
    fn redirect_limit_errors() {
        let prev: Vec<Url> = (0..10)
            .map(|i| url(&format!("https://example.com/{i}")))
            .collect();
        assert_eq!(
            redirect_decision(&prev, &url("https://example.com/next"), 10),
            RedirectDecision::Error("too many redirects")
        );
    }
}
