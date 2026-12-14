//! Download profiles: reusable connection, speed, folder and category
//! settings, matched to a download by host.
//!
//! Stored as JSON in the `download_profiles` settings key. The first profile
//! whose host list matches wins; a profile with an empty host list is a
//! catch-all. Explicit choices in the add dialog always win.

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Comma-separated hosts or suffixes. Empty = catch-all.
    #[serde(default)]
    pub hosts: String,
    #[serde(default)]
    pub connections: Option<u32>,
    /// Bytes per second. `None` = no per-download limit.
    #[serde(default)]
    pub speed_limit: Option<u64>,
    /// Folder for files that match. Empty = default folder.
    #[serde(default)]
    pub directory: String,
    /// Category name, matched ignoring case. Empty = none.
    #[serde(default)]
    pub category: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            hosts: String::new(),
            connections: None,
            speed_limit: None,
            directory: String::new(),
            category: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileBook {
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Default for ProfileBook {
    fn default() -> Self {
        // One catch-all profile so a fresh install has a real, visible entry
        // instead of an empty page. Users add host-specific ones above it.
        Self {
            profiles: vec![Profile {
                name: "Default".to_string(),
                ..Profile::default()
            }],
        }
    }
}

impl ProfileBook {
    /// Parse the stored JSON. Empty text gives the default book.
    pub fn parse(json: &str) -> Result<Self, String> {
        if json.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(json).map_err(|err| format!("Download profiles are not valid: {err}"))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{\"profiles\":[]}".to_string())
    }

    /// First profile that matches the URL's host, else the first catch-all.
    pub fn resolve(&self, url: &str) -> Option<&Profile> {
        let host = Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
            .unwrap_or_default();
        self.profiles
            .iter()
            .find(|profile| profile.matches_host(&host))
    }
}

impl Profile {
    fn matches_host(&self, host: &str) -> bool {
        let wanted: Vec<&str> = self
            .hosts
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .collect();
        if wanted.is_empty() {
            // A catch-all never claims a host it cannot see.
            return !host.is_empty();
        }
        wanted.iter().any(|entry| {
            let entry = entry.to_ascii_lowercase();
            host == entry || host.ends_with(&format!(".{entry}"))
        })
    }

    /// One-line summary for the settings list.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        let hosts = self.hosts.trim();
        parts.push(if hosts.is_empty() {
            "every host".to_string()
        } else {
            hosts.to_string()
        });
        if let Some(connections) = self.connections {
            parts.push(format!("{connections} connections"));
        }
        if let Some(limit) = self.speed_limit {
            parts.push(format!("{} KB/s", limit / 1024));
        }
        if !self.directory.trim().is_empty() {
            parts.push(format!("folder {}", self.directory.trim()));
        }
        if !self.category.trim().is_empty() {
            parts.push(format!("category {}", self.category.trim()));
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str, hosts: &str) -> Profile {
        Profile {
            name: name.to_string(),
            hosts: hosts.to_string(),
            ..Profile::default()
        }
    }

    #[test]
    fn empty_settings_give_one_default_profile() {
        let book = ProfileBook::parse("").expect("empty");
        assert_eq!(book.profiles.len(), 1);
        assert_eq!(book.profiles[0].name, "Default");
        assert!(book.resolve("https://a.test/x.zip").is_some());
    }

    #[test]
    fn host_rules_match_subdomains() {
        let book = ProfileBook {
            profiles: vec![profile("YouTube", "youtube.com, youtu.be")],
        };
        assert!(book.resolve("https://www.youtube.com/watch?v=1").is_some());
        assert!(book.resolve("https://youtu.be/1").is_some());
        assert!(book.resolve("https://vimeo.com/1").is_none());
    }

    #[test]
    fn order_decides_between_specific_and_catch_all() {
        let book = ProfileBook {
            profiles: vec![profile("Work", "work.test"), profile("Default", "")],
        };
        let matched = book.resolve("https://work.test/a.zip").expect("match");
        assert_eq!(matched.name, "Work");
        let other = book.resolve("https://home.test/a.zip").expect("catch-all");
        assert_eq!(other.name, "Default");
    }

    #[test]
    fn catch_all_does_not_match_an_unparsable_url() {
        let book = ProfileBook::default();
        assert!(book.resolve("not a url").is_none());
    }

    #[test]
    fn json_round_trip_and_bad_input() {
        let mut item = profile("Fast", "cdn.test");
        item.connections = Some(8);
        item.speed_limit = Some(1_048_576);
        let book = ProfileBook {
            profiles: vec![item],
        };
        let parsed = ProfileBook::parse(&book.to_json()).expect("parse");
        assert_eq!(parsed.profiles[0].connections, Some(8));
        assert_eq!(parsed.profiles[0].speed_limit, Some(1_048_576));
        assert!(ProfileBook::parse("{oops").is_err());
    }

    #[test]
    fn summary_mentions_the_actions() {
        let mut item = profile("Fast", "");
        item.connections = Some(8);
        assert!(item.summary().contains("every host"));
        assert!(item.summary().contains("8 connections"));
    }
}
