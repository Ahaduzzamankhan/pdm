//! Batch URL intake.
//!
//! Turns pasted text, `.txt` lists and `.csv` files into candidate download
//! URLs, flagging invalid entries and duplicates. Pure logic: no network, no
//! UI, no database. The view uses it to build the preview list and the
//! service uses the same rules when it starts the batch.
//!
//! Supported input, one entry per line:
//!   * a bare URL;
//!   * a line with extra text, where the first URL-looking token is used;
//!   * CSV rows (comma, semicolon or tab separated), where the first field
//!     that contains a URL is used. A header row with a `url`/`link` column
//!     is skipped.
//!
//! Blank lines and lines starting with `#` are comments.

use std::collections::HashSet;

use url::Url;

/// Why a line cannot become a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlIssue {
    /// Not a URL at all, or missing a host.
    Invalid,
    /// Valid URL, but not a scheme PDM downloads.
    Unsupported,
}

impl UrlIssue {
    pub fn label(self) -> &'static str {
        match self {
            Self::Invalid => "Invalid URL",
            Self::Unsupported => "Unsupported link",
        }
    }
}

/// One candidate from the imported text.
#[derive(Debug, Clone)]
pub struct BatchEntry {
    pub url: String,
    /// The source line, shown when the URL needs trimming or is invalid.
    pub source: String,
    /// The same URL appeared earlier in this batch.
    pub duplicate: bool,
    pub issue: Option<UrlIssue>,
}

impl BatchEntry {
    /// Rows the user may actually add.
    pub fn is_selectable(&self) -> bool {
        self.issue.is_none() && !self.duplicate
    }
}

/// Counts shown above the preview list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchSummary {
    pub total: usize,
    pub valid: usize,
    pub duplicates: usize,
    pub invalid: usize,
}

impl BatchSummary {
    pub fn describe(&self) -> String {
        format!(
            "{} link{}, {} duplicate{}, {} invalid",
            self.valid,
            plural(self.valid),
            self.duplicates,
            plural(self.duplicates),
            self.invalid
        )
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Parse an imported list or pasted text.
pub fn parse(text: &str) -> Vec<BatchEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut entries: Vec<BatchEntry> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || is_header(line) {
            continue;
        }
        let candidates = candidates_in(line);
        if candidates.is_empty() {
            entries.push(entry(line.to_string(), line.to_string(), &mut seen));
            continue;
        }
        for candidate in candidates {
            entries.push(entry(candidate, line.to_string(), &mut seen));
        }
    }
    entries
}

/// Summarize a parsed list. `total` counts every candidate line.
pub fn summarize(entries: &[BatchEntry]) -> BatchSummary {
    let mut summary = BatchSummary {
        total: entries.len(),
        ..Default::default()
    };
    for entry in entries {
        match entry.issue {
            Some(_) => summary.invalid += 1,
            None if entry.duplicate => summary.duplicates += 1,
            None => summary.valid += 1,
        }
    }
    summary
}

/// URLs the user selected, in list order.
pub fn selected_urls(entries: &[BatchEntry], selected: &[usize]) -> Vec<String> {
    selected
        .iter()
        .filter_map(|index| entries.get(*index))
        .filter(|entry| entry.is_selectable())
        .map(|entry| entry.url.clone())
        .collect()
}

/// Why a URL cannot be queued, or `None` when PDM can download it.
pub fn validate(url: &str) -> Option<UrlIssue> {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return Some(UrlIssue::Invalid);
    };
    match parsed.scheme() {
        "http" | "https" | "ftp" | "ftps" | "sftp" => {
            if parsed.host_str().map(str::is_empty).unwrap_or(true) {
                Some(UrlIssue::Invalid)
            } else {
                None
            }
        }
        "magnet" => None,
        "file" => {
            if parsed.path().to_ascii_lowercase().ends_with(".torrent") {
                None
            } else {
                Some(UrlIssue::Unsupported)
            }
        }
        _ => Some(UrlIssue::Unsupported),
    }
}

fn entry(url: String, source: String, seen: &mut HashSet<String>) -> BatchEntry {
    let issue = validate(&url);
    let duplicate = issue.is_none() && !seen.insert(url.to_ascii_lowercase());
    BatchEntry {
        url,
        source,
        duplicate,
        issue,
    }
}

const SCHEMES: [&str; 6] = [
    "http://", "https://", "ftp://", "ftps://", "sftp://", "magnet:?",
];

/// Every URL-looking token on a line, in order.
fn candidates_in(line: &str) -> Vec<String> {
    let lower = line.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut start = 0usize;
    while start < line.len() {
        let Some(offset) = SCHEMES
            .iter()
            .filter_map(|scheme| lower[start..].find(scheme))
            .min()
        else {
            break;
        };
        let begin = start + offset;
        let tail = &line[begin..];
        let end = tail
            .find(|character: char| {
                character.is_whitespace()
                    || matches!(
                        character,
                        '"' | '\'' | '<' | '>' | ')' | ']' | '}' | ',' | ';'
                    )
            })
            .unwrap_or(tail.len());
        let candidate = tail[..end]
            .trim_end_matches(|character: char| {
                matches!(character, '.' | ',' | ';' | ':' | '!' | '?')
            })
            .trim();
        if !candidate.is_empty() {
            found.push(candidate.to_string());
        }
        if begin + end >= line.len() {
            break;
        }
        start = begin + end + 1;
    }
    found
}

/// A CSV header such as `url,name` or `links` is not a download.
fn is_header(line: &str) -> bool {
    let fields: Vec<&str> = line
        .split([',', ';', '\t'])
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .collect();
    if fields.is_empty() {
        return false;
    }
    let all_words = fields.iter().all(|field| {
        field.chars().all(|character| {
            character.is_ascii_alphabetic() || matches!(character, ' ' | '_' | '-')
        })
    });
    all_words
        && fields.iter().any(|field| {
            matches!(
                field.to_ascii_lowercase().as_str(),
                "url" | "urls" | "link" | "links" | "download" | "downloads" | "address"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_list_parses() {
        let entries = parse("https://a.test/one.zip\nhttps://b.test/two.zip\n");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(BatchEntry::is_selectable));
        assert_eq!(
            summarize(&entries),
            BatchSummary {
                total: 2,
                valid: 2,
                duplicates: 0,
                invalid: 0
            }
        );
    }

    #[test]
    fn trailing_punctuation_is_trimmed() {
        let entries = parse("See (https://a.test/file.zip).");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].url, "https://a.test/file.zip");
        assert!(entries[0].issue.is_none());
    }

    #[test]
    fn csv_rows_use_the_url_field_and_skip_the_header() {
        let entries = parse("name,url\nOne,https://a.test/one.zip\nTwo,https://b.test/two.zip\n");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://a.test/one.zip");
    }

    #[test]
    fn duplicates_are_flagged_once() {
        let entries = parse("https://a.test/x\nhttps://A.test/x\n");
        assert_eq!(entries.len(), 2);
        assert!(!entries[0].duplicate);
        assert!(entries[1].duplicate);
        assert_eq!(summarize(&entries).duplicates, 1);
    }

    #[test]
    fn invalid_and_unsupported_lines_are_reported() {
        let entries = parse("not a link\njavascript:alert(1)\n");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].issue, Some(UrlIssue::Invalid));
        assert_eq!(entries[1].issue, Some(UrlIssue::Unsupported));
        assert_eq!(summarize(&entries).invalid, 2);
        assert!(selected_urls(&entries, &[0, 1]).is_empty());
    }

    #[test]
    fn unsupported_scheme_is_distinguished() {
        assert_eq!(
            validate("mailto:someone@example.com"),
            Some(UrlIssue::Unsupported)
        );
        assert_eq!(validate("https://example.com/x.zip"), None);
        assert_eq!(validate("magnet:?xt=urn:btih:abc"), None);
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let entries = parse("\n# header comment\nhttps://a.test/x\n   \n");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn selected_urls_keeps_order_and_skips_unselectable() {
        let entries = parse("https://a.test/x\nhttps://a.test/x\nbad\nhttps://b.test/y\n");
        let urls = selected_urls(&entries, &[3, 1, 0, 2]);
        assert_eq!(urls, vec!["https://b.test/y", "https://a.test/x"]);
    }
}
