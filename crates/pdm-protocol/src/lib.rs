//! The adapter seam between the engine and each transport.
//!
//! An adapter identifies its protocol, inspects a resource, reports the
//! capabilities it actually observed, authenticates, opens a byte stream and
//! classifies errors. Scheduling and storage sit above this trait and never
//! depend on a concrete transport.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use pdm_core::{ByteRange, CancelToken, ErrorClass, Protocol, ResourceInfo};
use thiserror::Error;
use url::Url;

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, ProtocolError>> + Send + 'static>>;

/// How to authenticate against a resource. Values are never logged.
#[derive(Debug, Clone, Default)]
pub enum Auth {
    #[default]
    Anonymous,
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
}

impl Auth {
    /// True for anything that carries a secret.
    pub fn is_secret(&self) -> bool {
        !matches!(self, Auth::Anonymous)
    }

    /// Redacted form for logs.
    pub fn describe(&self) -> &'static str {
        match self {
            Auth::Anonymous => "anonymous",
            Auth::Basic { .. } => "basic",
            Auth::Bearer { .. } => "bearer",
        }
    }
}

/// Everything one adapter call needs.
#[derive(Debug, Clone)]
pub struct TransferTarget {
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub auth: Auth,
}

impl TransferTarget {
    pub fn new(url: Url) -> Self {
        Self {
            url,
            headers: Vec::new(),
            auth: Auth::Anonymous,
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers = headers;
        self
    }

    pub fn with_auth(mut self, auth: Auth) -> Self {
        self.auth = auth;
        self
    }

    /// Header list safe to log.
    pub fn redacted_headers(&self) -> Vec<(String, String)> {
        self.headers
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    if crate::is_sensitive_header(name) {
                        "<redacted>".to_string()
                    } else {
                        value.clone()
                    },
                )
            })
            .collect()
    }
}

fn is_sensitive_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "x-api-key" | "x-auth-token"
    )
}

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("network error: {0}")]
    Network(String),
    #[error("request timed out")]
    Timeout,
    #[error("authentication failed: {0}")]
    Authentication(String),
    #[error("access denied by the server")]
    Authorization,
    #[error("resource not found")]
    NotFound,
    #[error("server does not honour range requests")]
    RangeUnsupported,
    #[error("server returned an invalid range: {0}")]
    RangeInvalid(String),
    #[error("server asked to retry after {retry_after:?}")]
    RateLimited { retry_after: Option<Duration> },
    #[error("integrity check failed: {0}")]
    Integrity(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("transfer canceled")]
    Canceled,
    #[error("protocol is not supported")]
    Unsupported,
}

impl ProtocolError {
    pub fn class(&self) -> ErrorClass {
        match self {
            ProtocolError::Network(_) => ErrorClass::Network,
            ProtocolError::Timeout => ErrorClass::Timeout,
            ProtocolError::Authentication(_) => ErrorClass::Authentication,
            ProtocolError::Authorization => ErrorClass::Authorization,
            ProtocolError::NotFound => ErrorClass::NotFound,
            ProtocolError::RangeUnsupported | ProtocolError::RangeInvalid(_) => {
                ErrorClass::RangeUnsupported
            }
            ProtocolError::RateLimited { .. } => ErrorClass::RateLimited,
            ProtocolError::Integrity(_) => ErrorClass::Integrity,
            ProtocolError::Protocol(_) | ProtocolError::Unsupported => ErrorClass::Protocol,
            ProtocolError::Canceled => ErrorClass::Canceled,
        }
    }

    pub fn is_retryable(&self) -> bool {
        self.class().is_retryable()
    }

    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            ProtocolError::RateLimited { retry_after } => *retry_after,
            _ => None,
        }
    }
}

/// The common asynchronous adapter interface.
#[async_trait]
pub trait ProtocolAdapter: Send + Sync {
    /// Stable protocol identity.
    fn protocol(&self) -> Protocol;

    /// Inspect a resource and report only capabilities the server proved.
    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError>;

    /// Open a byte stream for the whole resource or a range. A range request
    /// must fail if the server ignores it; writing a whole body at a range
    /// offset would corrupt the file.
    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError>;
}

/// Maps a URL scheme to the registered adapter. Capabilities still come from
/// inspection, never from this lookup.
#[derive(Default, Clone)]
pub struct AdapterRegistry {
    adapters: HashMap<Protocol, Arc<dyn ProtocolAdapter>>,
}

impl AdapterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, adapter: Arc<dyn ProtocolAdapter>) {
        self.adapters.insert(adapter.protocol(), adapter);
    }

    pub fn get(&self, protocol: Protocol) -> Option<Arc<dyn ProtocolAdapter>> {
        self.adapters.get(&protocol).cloned()
    }

    pub fn for_url(&self, url: &Url) -> Option<Arc<dyn ProtocolAdapter>> {
        Protocol::of(url).and_then(|protocol| self.get(protocol))
    }

    pub fn supports(&self, protocol: Protocol) -> bool {
        self.adapters.contains_key(&protocol)
    }

    pub fn protocols(&self) -> Vec<Protocol> {
        let mut protocols: Vec<Protocol> = self.adapters.keys().copied().collect();
        protocols.sort_by_key(|protocol| format!("{protocol:?}"));
        protocols
    }
}

/// Reject a range that does not fit the advertised resource.
pub fn validate_range(range: ByteRange, total: Option<u64>) -> Result<ByteRange, ProtocolError> {
    if range.is_empty() {
        return Err(ProtocolError::RangeInvalid("empty range".to_string()));
    }
    if let Some(total) = total {
        if range.start >= total || range.end >= total {
            return Err(ProtocolError::RangeInvalid(format!(
                "range {}-{} exceeds size {}",
                range.start, range.end, total
            )));
        }
    }
    Ok(range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_core::Capabilities;

    struct Fake(Protocol);

    #[async_trait]
    impl ProtocolAdapter for Fake {
        fn protocol(&self) -> Protocol {
            self.0
        }

        async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
            Ok(ResourceInfo {
                protocol: self.0,
                requested_url: target.url.to_string(),
                final_url: target.url.to_string(),
                file_name: "file.bin".to_string(),
                content_type: None,
                total_bytes: Some(10),
                capabilities: Capabilities::single_stream(true),
                etag: None,
                last_modified: None,
            })
        }

        async fn open(
            &self,
            _target: &TransferTarget,
            _range: Option<ByteRange>,
            _cancel: CancelToken,
        ) -> Result<ByteStream, ProtocolError> {
            Err(ProtocolError::Unsupported)
        }
    }

    #[test]
    fn registry_resolves_by_scheme() {
        let mut registry = AdapterRegistry::new();
        registry.register(Arc::new(Fake(Protocol::Http)));
        let url = Url::parse("https://example.com/file").unwrap();
        assert!(registry.for_url(&url).is_some());
        assert!(registry.get(Protocol::Ftp).is_none());
    }

    #[test]
    fn error_classes_drive_retries() {
        assert!(ProtocolError::Timeout.is_retryable());
        assert!(ProtocolError::RateLimited { retry_after: None }.is_retryable());
        assert!(!ProtocolError::NotFound.is_retryable());
        assert!(!ProtocolError::Canceled.is_retryable());
    }

    #[test]
    fn range_validation_rejects_overshoot() {
        let range = ByteRange::new(0, 9).unwrap();
        assert!(validate_range(range, Some(10)).is_ok());
        assert!(validate_range(range, Some(5)).is_err());
    }

    #[test]
    fn secrets_are_not_in_log_safe_shapes() {
        let target = TransferTarget::new(Url::parse("https://example.com").unwrap())
            .with_auth(Auth::Bearer {
                token: "secret".to_string(),
            })
            .with_headers(vec![("Authorization".into(), "Bearer secret".into())]);
        assert_eq!(target.auth.describe(), "bearer");
        assert_eq!(target.redacted_headers()[0].1, "<redacted>");
    }
}
