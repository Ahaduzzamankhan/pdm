//! Download rules: automatic folder, file-name and category choices.
//!
//! The user writes an ordered list of rules in Settings → Rules. The first
//! enabled rule that matches a new download decides; later rules are not
//! consulted. A rule can never overwrite a file (`unique_destination` still
//! runs) and can never escape the download root: paths with `..` are dropped
//! and name separators are replaced.
//!
//! Rules are stored as JSON in the `download_rules` setting, so no schema
//! migration is needed and an older build simply ignores the key.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use url::Url;

/// What a rule looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleField {
    /// Host name, or a suffix such as `example.com` (matches subdomains).
    Domain,
    /// File extension without the dot.
    Extension,
    /// Part of the full URL.
    UrlContains,
    /// Part of the file name.
    FileName,
}

impl RuleField {
    pub const ALL: [RuleField; 4] = [
        RuleField::Domain,
        RuleField::Extension,
        RuleField::UrlContains,
        RuleField::FileName,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Domain => "Domain",
            Self::Extension => "Extension",
            Self::UrlContains => "URL contains",
            Self::FileName => "File name",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::Extension => "extension",
            Self::UrlContains => "url",
            Self::FileName => "name",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "extension" => Self::Extension,
            "url" => Self::UrlContains,
            "name" => Self::FileName,
            _ => Self::Domain,
        }
    }
}

/// One rule. Empty action fields leave that part unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub field: RuleField,
    pub pattern: String,
    /// Destination folder: an absolute path, or a folder under the default
    /// download folder.
    #[serde(default)]
    pub folder: String,
    /// Name template: `{name}`, `{ext}`, `{domain}`, `{date}`.
    #[serde(default)]
    pub rename: String,
    /// Category name from the category list (case-insensitive).
    #[serde(default)]
    pub category: String,
}

fn enabled_by_default() -> bool {
    true
}

/// The list of rules, in priority order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleSet {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// What a matched rule asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleOutcome {
    /// Position in the list (0 is highest priority).
    pub index: usize,
    /// Human-readable summary, stored with the download history.
    pub description: String,
    pub file_name: Option<String>,
    pub folder: Option<PathBuf>,
    pub category: Option<String>,
}

impl RuleSet {
    /// Parse the stored JSON. Empty text means "no rules".
    pub fn parse(json: &str) -> Result<Self, String> {
        if json.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(json).map_err(|err| format!("Download rules are not valid: {err}"))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{\"rules\":[]}".to_string())
    }

    /// First enabled rule that matches, or `None`.
    pub fn first_match(&self, url: &str, file_name: &str) -> Option<RuleOutcome> {
        let host = Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
            .unwrap_or_default();
        let url_lower = url.to_ascii_lowercase();
        self.rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.enabled)
            .find_map(|(index, rule)| {
                rule.matches(&host, &url_lower, file_name)
                    .then(|| rule.outcome(index, &host, file_name))
            })
    }
}

impl Rule {
    /// Short description of the actions, for the Settings list.
    pub fn action_summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.folder.trim().is_empty() {
            parts.push(format!("folder {}", self.folder.trim()));
        }
        if !self.rename.trim().is_empty() {
            parts.push(format!("rename {}", self.rename.trim()));
        }
        if !self.category.trim().is_empty() {
            parts.push(format!("category {}", self.category.trim()));
        }
        parts.join(", ")
    }

    fn matches(&self, host: &str, url_lower: &str, file_name: &str) -> bool {
        let pattern = self.pattern.trim().to_ascii_lowercase();
        if pattern.is_empty() {
            return false;
        }
        match self.field {
            RuleField::Domain => host == pattern || host.ends_with(&format!(".{pattern}")),
            RuleField::Extension => {
                extension_of(file_name).as_deref() == Some(pattern.trim_start_matches('.'))
            }
            RuleField::UrlContains => url_lower.contains(&pattern),
            RuleField::FileName => file_name.to_ascii_lowercase().contains(&pattern),
        }
    }

    fn outcome(&self, index: usize, host: &str, file_name: &str) -> RuleOutcome {
        let folder = folder_path(&self.folder);
        let renamed = render_template(self.rename.trim(), file_name, host)
            .filter(|name| !name.trim().is_empty());
        let category = {
            let name = self.category.trim();
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        };
        let mut parts = Vec::new();
        if let Some(folder) = &folder {
            parts.push(format!("folder {}", folder.display()));
        }
        if let Some(name) = &renamed {
            parts.push(format!("name {name}"));
        }
        if let Some(category) = &category {
            parts.push(format!("category {category}"));
        }
        RuleOutcome {
            index,
            description: parts.join(", "),
            file_name: renamed,
            folder,
            category,
        }
    }
}

/// Render a name template. The original extension is kept when the template
/// does not contain `{ext}`.
pub fn render_template(template: &str, file_name: &str, host: &str) -> Option<String> {
    if template.trim().is_empty() {
        return None;
    }
    let stem = file_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file_name);
    let extension = extension_of(file_name).unwrap_or_default();
    let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let rendered = template
        .replace("{name}", stem)
        .replace("{ext}", &extension)
        .replace("{domain}", host)
        .replace("{date}", &date);
    let rendered = rendered.trim();
    if rendered.is_empty() {
        return None;
    }
    // A name, not a path: separators can never widen the destination.
    let mut rendered = rendered.replace(['/', '\\'], "-");
    // No traversal and no hidden name: collapse dot runs and drop leading dots.
    while rendered.contains("..") {
        rendered = rendered.replace("..", ".");
    }
    let rendered = rendered.trim_start_matches('.').trim();
    if rendered.is_empty() {
        return None;
    }
    if extension.is_empty()
        || rendered
            .to_ascii_lowercase()
            .ends_with(&format!(".{extension}"))
    {
        Some(rendered.to_string())
    } else {
        Some(format!("{rendered}.{extension}"))
    }
}

fn folder_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

fn extension_of(file_name: &str) -> Option<String> {
    let (_, extension) = file_name.rsplit_once('.')?;
    if extension.is_empty() {
        return None;
    }
    Some(extension.to_ascii_lowercase())
}

/// One automatic action, shown in Settings so the user can see what happened
/// and why.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActivityEntry {
    pub at: String,
    pub url: String,
    pub file_name: String,
    /// 1-based rule number, for the UI.
    pub rule: usize,
    pub action: String,
}

const ACTIVITY_FILE: &str = "rules-activity.jsonl";
const ACTIVITY_MAX_BYTES: u64 = 64 * 1024;

/// Append an automatic action. Best effort: a failure never affects the
/// download itself.
pub fn record_activity(data_dir: &Path, url: &str, file_name: &str, outcome: &RuleOutcome) {
    let entry = ActivityEntry {
        at: chrono::Utc::now().to_rfc3339(),
        url: url.to_string(),
        file_name: file_name.to_string(),
        rule: outcome.index + 1,
        action: outcome.description.clone(),
    };
    let path = data_dir.join(ACTIVITY_FILE);
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
    // Keep the log small without losing the newest entries.
    if std::fs::metadata(&path)
        .map(|meta| meta.len() > ACTIVITY_MAX_BYTES)
        .unwrap_or(false)
    {
        let recent = recent_activity(data_dir, 100);
        let text = recent
            .iter()
            .rev()
            .filter_map(|entry| serde_json::to_string(entry).ok())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(&path, format!("{text}\n"));
    }
}

/// Newest first, at most `limit` entries.
pub fn recent_activity(data_dir: &Path, limit: usize) -> Vec<ActivityEntry> {
    let Ok(text) = std::fs::read_to_string(data_dir.join(ACTIVITY_FILE)) else {
        return Vec::new();
    };
    let mut entries: Vec<ActivityEntry> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    if entries.len() > limit {
        entries = entries.split_off(entries.len() - limit);
    }
    entries.reverse();
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: RuleField, pattern: &str) -> Rule {
        Rule {
            enabled: true,
            field,
            pattern: pattern.to_string(),
            folder: String::new(),
            rename: String::new(),
            category: String::new(),
        }
    }

    #[test]
    fn empty_set_matches_nothing() {
        let set = RuleSet::default();
        assert!(
            set.first_match("https://example.com/a.zip", "a.zip")
                .is_none()
        );
    }

    #[test]
    fn domain_rule_matches_subdomains() {
        let set = RuleSet {
            rules: vec![rule(RuleField::Domain, "example.com")],
        };
        assert!(
            set.first_match("https://cdn.example.com/a.zip", "a.zip")
                .is_some()
        );
        assert!(
            set.first_match("https://example.com/a.zip", "a.zip")
                .is_some()
        );
        assert!(
            set.first_match("https://notexample.com/a.zip", "a.zip")
                .is_none()
        );
    }

    #[test]
    fn extension_rule_matches_case_insensitively() {
        let set = RuleSet {
            rules: vec![rule(RuleField::Extension, ".ZIP")],
        };
        assert!(set.first_match("https://a.test/x.zip", "x.zip").is_some());
        assert!(set.first_match("https://a.test/x.zip", "x.mkv").is_none());
    }

    #[test]
    fn first_matching_rule_wins() {
        let mut first = rule(RuleField::Extension, "zip");
        first.folder = "Archives".to_string();
        let mut second = rule(RuleField::Extension, "zip");
        second.folder = "Second".to_string();
        let set = RuleSet {
            rules: vec![first, second],
        };
        let outcome = set
            .first_match("https://a.test/x.zip", "x.zip")
            .expect("match");
        assert_eq!(outcome.index, 0);
        assert_eq!(outcome.folder, Some(PathBuf::from("Archives")));
    }

    #[test]
    fn disabled_rules_are_skipped() {
        let mut disabled = rule(RuleField::Domain, "example.com");
        disabled.enabled = false;
        let set = RuleSet {
            rules: vec![disabled],
        };
        assert!(
            set.first_match("https://example.com/a.zip", "a.zip")
                .is_none()
        );
    }

    #[test]
    fn rename_template_keeps_the_extension() {
        let name =
            render_template("{name}-{domain}", "movie.mkv", "cdn.example.com").expect("name");
        assert_eq!(name, "movie-cdn.example.com.mkv");
        let with_ext =
            render_template("{name}-{date}.{ext}", "movie.mkv", "cdn.example.com").expect("name");
        assert!(with_ext.starts_with("movie-"));
        assert!(with_ext.ends_with(".mkv"));
    }

    #[test]
    fn rename_template_cannot_create_paths() {
        let name = render_template("../{name}", "file.zip", "host").expect("name");
        assert!(!name.contains(".."));
        assert!(!name.contains('/'));
        assert!(!name.contains('\\'));
    }

    #[test]
    fn folder_with_traversal_is_rejected() {
        assert_eq!(folder_path("../etc"), None);
        assert_eq!(folder_path("Archives"), Some(PathBuf::from("Archives")));
    }

    #[test]
    fn json_round_trip_and_invalid_input() {
        let set = RuleSet {
            rules: vec![rule(RuleField::UrlContains, "release")],
        };
        let json = set.to_json();
        let parsed = RuleSet::parse(&json).expect("parse");
        assert_eq!(parsed.rules.len(), 1);
        assert_eq!(parsed.rules[0].field, RuleField::UrlContains);
        assert!(RuleSet::parse("{not json").is_err());
        assert!(RuleSet::parse("").expect("empty").rules.is_empty());
    }

    #[test]
    fn activity_log_round_trip() {
        let dir = std::env::temp_dir().join(format!("pdm-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let outcome = RuleOutcome {
            index: 1,
            description: "folder Archives".to_string(),
            file_name: None,
            folder: Some(PathBuf::from("Archives")),
            category: None,
        };
        record_activity(&dir, "https://a.test/x.zip", "x.zip", &outcome);
        let entries = recent_activity(&dir, 10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].rule, 2);
        assert_eq!(entries[0].action, "folder Archives");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn category_and_folder_are_reported() {
        let mut rule = rule(RuleField::FileName, "setup");
        rule.folder = "Installers".to_string();
        rule.category = "Programs".to_string();
        let set = RuleSet { rules: vec![rule] };
        let outcome = set
            .first_match("https://a.test/setup.exe", "setup.exe")
            .expect("match");
        assert_eq!(outcome.folder, Some(PathBuf::from("Installers")));
        assert_eq!(outcome.category.as_deref(), Some("Programs"));
        assert!(outcome.description.contains("Installers"));
    }
}
