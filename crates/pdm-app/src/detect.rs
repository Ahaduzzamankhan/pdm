//! Smart clipboard detection.
//!
//! Decides whether text copied to the clipboard is a single download link that
//! PDM may offer to add. The decision uses the user's rules (host allowlist and
//! file-extension allowlist), and ignores anything that is not one plain link.
//!
//! Privacy: the text stays in memory. Nothing is stored, uploaded or logged,
//! and the caller only keeps a short set of comparison keys to avoid offering
//! the same link twice.

use std::collections::HashSet;

use url::Url;

/// Longest clipboard text still treated as a single link.
const MAX_LENGTH: usize = 2048;

/// Detection rules derived from settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardRules {
    /// Lowercase host names or suffixes; empty means any host.
    pub hosts: Vec<String>,
    /// Lowercase extensions without the dot; empty means any extension.
    pub extensions: Vec<String>,
}

impl ClipboardRules {
    /// Build rules from comma-separated settings values.
    pub fn new(hosts: &str, extensions: &str) -> Self {
        Self {
            hosts: split_list(hosts),
            extensions: split_list(extensions)
                .into_iter()
                .map(|value| value.trim_start_matches('.').to_string())
                .collect(),
        }
    }

    /// Exact host or a subdomain of an allowed host.
    pub fn allows_host(&self, host: &str) -> bool {
        if self.hosts.is_empty() {
            return true;
        }
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.hosts
            .iter()
            .any(|rule| host == *rule || host.ends_with(&format!(".{rule}")))
    }

    /// Links without an extension are rejected while a list is configured,
    /// because PDM cannot confirm what they are.
    pub fn allows_extension(&self, url: &Url) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        match extension_of(url) {
            Some(extension) => self.extensions.iter().any(|allowed| *allowed == extension),
            None => false,
        }
    }
}

/// The result of looking at the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardHit {
    /// Not a link, a multi-line paste, or rejected by the rules.
    Ignore,
    /// A new link that PDM may offer. `key` is the comparison key.
    Offer { url: String, key: String },
    /// The same link was already offered in this session.
    Duplicate,
}

/// Classify clipboard text. `offered` holds keys of links already suggested.
pub fn classify(text: &str, rules: &ClipboardRules, offered: &HashSet<String>) -> ClipboardHit {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_LENGTH {
        return ClipboardHit::Ignore;
    }
    // One link only: any whitespace or control character means this is a
    // copied paragraph or list, which belongs in Batch, not a suggestion.
    if trimmed
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return ClipboardHit::Ignore;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return ClipboardHit::Ignore;
    };
    if !matches!(parsed.scheme(), "http" | "https" | "ftp" | "ftps" | "sftp") {
        return ClipboardHit::Ignore;
    }
    let Some(host) = parsed.host_str().filter(|host| !host.is_empty()) else {
        return ClipboardHit::Ignore;
    };
    if !rules.allows_host(host) || !rules.allows_extension(&parsed) {
        return ClipboardHit::Ignore;
    }
    let key = normalize(&parsed);
    if offered.contains(&key) {
        return ClipboardHit::Duplicate;
    }
    ClipboardHit::Offer {
        url: trimmed.to_string(),
        key,
    }
}

/// Stable comparison key: scheme, lowercase host, port and path, plus the
/// query (it often selects the file). The fragment is dropped because it only
/// changes the page position.
pub fn normalize(url: &Url) -> String {
    let mut key = String::new();
    key.push_str(url.scheme());
    key.push_str("://");
    if let Some(host) = url.host_str() {
        key.push_str(&host.to_ascii_lowercase());
    }
    if let Some(port) = url.port() {
        key.push(':');
        key.push_str(&port.to_string());
    }
    key.push_str(url.path());
    if let Some(query) = url.query() {
        key.push('?');
        key.push_str(query);
    }
    key
}

/// Comparison key for a URL string, when it parses.
pub fn key_for(text: &str) -> Option<String> {
    Url::parse(text.trim()).ok().map(|url| normalize(&url))
}

fn extension_of(url: &Url) -> Option<String> {
    let name = url.path_segments()?.next_back()?;
    let (_, extension) = name.rsplit_once('.')?;
    if extension.is_empty() {
        return None;
    }
    Some(extension.to_ascii_lowercase())
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|item| {
            item.trim()
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|item| !item.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|key| key.to_string()).collect()
    }

    #[test]
    fn single_https_link_is_offered() {
        let rules = ClipboardRules::default();
        let hit = classify("https://example.com/file.zip", &rules, &HashSet::new());
        assert!(matches!(hit, ClipboardHit::Offer { .. }));
    }

    #[test]
    fn multi_line_or_paragraph_text_is_ignored() {
        let rules = ClipboardRules::default();
        let text = "https://a.test/x.zip\nhttps://b.test/y.zip";
        assert_eq!(
            classify(text, &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
        assert_eq!(
            classify("see https://a.test/x.zip here", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
    }

    #[test]
    fn non_download_schemes_are_ignored() {
        let rules = ClipboardRules::default();
        assert_eq!(
            classify("javascript:alert(1)", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
        assert_eq!(
            classify("mailto:someone@example.com", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
    }

    #[test]
    fn host_rules_accept_subdomains_only() {
        let rules = ClipboardRules::new("example.com", "");
        assert!(rules.allows_host("example.com"));
        assert!(rules.allows_host("cdn.example.com"));
        assert!(!rules.allows_host("notexample.com"));
    }

    #[test]
    fn host_rule_rejects_other_hosts() {
        let rules = ClipboardRules::new("example.com", "");
        assert_eq!(
            classify("https://other.test/file.zip", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
        assert!(matches!(
            classify("https://cdn.example.com/file.zip", &rules, &HashSet::new()),
            ClipboardHit::Offer { .. }
        ));
    }

    #[test]
    fn extension_rules_filter_links() {
        let rules = ClipboardRules::new("", "zip, .mkv");
        assert!(matches!(
            classify("https://a.test/x.zip", &rules, &HashSet::new()),
            ClipboardHit::Offer { .. }
        ));
        assert_eq!(
            classify("https://a.test/page.html", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
        assert_eq!(
            classify("https://a.test/download", &rules, &HashSet::new()),
            ClipboardHit::Ignore
        );
    }

    #[test]
    fn duplicate_offers_are_flagged() {
        let rules = ClipboardRules::default();
        let key = key_for("https://EXAMPLE.com/file.zip").expect("valid url");
        assert_eq!(
            classify("https://example.com/file.zip", &rules, &offered(&[&key])),
            ClipboardHit::Duplicate
        );
    }

    #[test]
    fn normalize_ignores_host_case_and_fragment() {
        let a = key_for("https://Example.COM/a.zip#part2").expect("valid url");
        let b = key_for("https://example.com/a.zip").expect("valid url");
        assert_eq!(a, b);
    }

    #[test]
    fn query_string_is_part_of_the_key() {
        let a = key_for("https://example.com/get.php?id=1").expect("valid url");
        let b = key_for("https://example.com/get.php?id=2").expect("valid url");
        assert_ne!(a, b);
    }
}
