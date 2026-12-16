//! UI string table: resolved locale with English fallback (groundwork).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
}

/// UI copy for one locale; fields are static strings.
pub struct Strings {
    pub nav_dashboard: &'static str,
    pub nav_all: &'static str,
    pub nav_downloading: &'static str,
    pub nav_queued: &'static str,
    pub nav_paused: &'static str,
    pub nav_completed: &'static str,
    pub nav_failed: &'static str,
    pub nav_history: &'static str,
    pub nav_settings: &'static str,
    pub nav_all_categories: &'static str,
    pub section_library: &'static str,
    pub section_categories: &'static str,
    pub section_additional: &'static str,
    pub dashboard_title: &'static str,
    pub dashboard_subtitle: &'static str,
    pub stat_active: &'static str,
    pub stat_completed: &'static str,
    pub stat_total: &'static str,
    pub stat_failed: &'static str,
    pub section_active: &'static str,
    pub section_recent: &'static str,
    pub section_activity: &'static str,
    pub view_all: &'static str,
}

static ENGLISH: Strings = Strings {
    nav_dashboard: "Dashboard",
    nav_all: "All Downloads",
    nav_downloading: "Downloading",
    nav_queued: "Queues",
    nav_paused: "Paused",
    nav_completed: "Completed",
    nav_failed: "Failed",
    nav_history: "History",
    nav_settings: "Settings",
    nav_all_categories: "All Categories",
    section_library: "LIBRARY",
    section_categories: "CATEGORIES",
    section_additional: "ADDITIONAL",
    dashboard_title: "Dashboard",
    dashboard_subtitle: "Overview of your download activity.",
    stat_active: "ACTIVE DOWNLOADS",
    stat_completed: "COMPLETED",
    stat_total: "TOTAL DOWNLOADED",
    stat_failed: "FAILED",
    section_active: "Active downloads",
    section_recent: "Recent downloads",
    section_activity: "Download activity",
    view_all: "View all",
};

/// Strings for a settings locale value (system resolves from environment).
pub fn strings_for(setting: &str) -> &'static Strings {
    match resolve_locale(setting) {
        Locale::En => &ENGLISH,
    }
}

/// Resolve locale tag to shipped locale; unknown tags fall back to English.
pub fn resolve_locale(setting: &str) -> Locale {
    let tag = setting.trim();
    if tag.eq_ignore_ascii_case("system") || tag.is_empty() {
        locale_for_tag(&system_tag())
    } else {
        locale_for_tag(tag)
    }
}

fn system_tag() -> String {
    for key in ["PDM_LOCALE", "LC_ALL", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }
    String::new()
}

/// Primary subtag to locale; only English ships today.
fn locale_for_tag(tag: &str) -> Locale {
    // Only English ships today; other tags fall back to it.
    let _primary = tag.trim().to_ascii_lowercase();
    Locale::En
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_tags_resolve_english() {
        assert_eq!(locale_for_tag("en"), Locale::En);
        assert_eq!(locale_for_tag("en-US"), Locale::En);
        assert_eq!(locale_for_tag("EN_gb"), Locale::En);
    }

    #[test]
    fn unknown_and_empty_tags_fall_back() {
        assert_eq!(locale_for_tag("fr-FR"), Locale::En);
        assert_eq!(locale_for_tag(""), Locale::En);
        assert_eq!(resolve_locale("de-DE"), Locale::En);
    }
}
