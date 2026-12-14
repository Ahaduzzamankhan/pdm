//! Bandwidth by time of day.
//!
//! The user writes windows such as `22:00-06:00=2048, 09:00-18:00=512`
//! (KB/s). While a window is active it replaces the plain global limit. A
//! window that wraps midnight (`22:00-06:00`) covers both sides of the day
//! boundary. `=0` means unlimited inside the window.
//!
//! Pure logic with unit tests: the service ticker only reads the result.

/// One time window and the limit it applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandwidthWindow {
    /// Minutes from midnight, inclusive.
    pub start: u32,
    /// Minutes from midnight, exclusive.
    pub end: u32,
    /// Bytes per second. `None` = unlimited.
    pub limit: Option<u64>,
}

impl BandwidthWindow {
    pub fn contains(&self, minutes: u32) -> bool {
        let minutes = minutes % (24 * 60);
        if self.start == self.end {
            // A zero-length window never applies: "22:00-22:00" is a typo,
            // not a 24-hour block.
            return false;
        }
        if self.start < self.end {
            minutes >= self.start && minutes < self.end
        } else {
            minutes >= self.start || minutes < self.end
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BandwidthSchedule {
    pub windows: Vec<BandwidthWindow>,
}

impl BandwidthSchedule {
    /// Parse the stored text. Empty text means "no windows".
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut windows = Vec::new();
        for raw in text.split([',', '\n', ';']) {
            let entry = raw.trim();
            if entry.is_empty() {
                continue;
            }
            windows.push(parse_entry(entry)?);
        }
        Ok(Self { windows })
    }

    /// Limit for the given minute of the day. `None` = no window applies and
    /// the normal global limit stays in force.
    pub fn limit_at(&self, minutes: u32) -> Option<Option<u64>> {
        self.windows
            .iter()
            .find(|window| window.contains(minutes))
            .map(|window| window.limit)
    }
}

fn parse_entry(entry: &str) -> Result<BandwidthWindow, String> {
    let (range, limit) = entry
        .split_once('=')
        .ok_or_else(|| format!("\"{entry}\" needs a limit, e.g. 22:00-06:00=2048"))?;
    let (start, end) = range
        .split_once('-')
        .ok_or_else(|| format!("\"{entry}\" needs a time range, e.g. 22:00-06:00"))?;
    let start = parse_minutes(start)
        .ok_or_else(|| format!("\"{entry}\" has an invalid start time (use HH:MM)"))?;
    let end = parse_minutes(end)
        .ok_or_else(|| format!("\"{entry}\" has an invalid end time (use HH:MM)"))?;
    let kb: u64 = limit
        .trim()
        .parse()
        .map_err(|_| format!("\"{entry}\" has an invalid limit (KB/s)"))?;
    Ok(BandwidthWindow {
        start,
        end,
        limit: if kb == 0 {
            None
        } else {
            Some(kb.saturating_mul(1024))
        },
    })
}

fn parse_minutes(value: &str) -> Option<u32> {
    let (hours, minutes) = value.trim().split_once(':')?;
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(hours * 60 + minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_has_no_windows() {
        let schedule = BandwidthSchedule::parse("").expect("empty");
        assert!(schedule.windows.is_empty());
        assert_eq!(schedule.limit_at(600), None);
    }

    #[test]
    fn a_day_window_applies_inside_only() {
        let schedule = BandwidthSchedule::parse("09:00-18:00=512").expect("parse");
        assert_eq!(schedule.limit_at(9 * 60), Some(Some(512 * 1024)));
        assert_eq!(schedule.limit_at(17 * 60 + 59), Some(Some(512 * 1024)));
        assert_eq!(schedule.limit_at(18 * 60), None);
        assert_eq!(schedule.limit_at(8 * 60), None);
    }

    #[test]
    fn windows_that_wrap_midnight_cover_both_sides() {
        let schedule = BandwidthSchedule::parse("22:00-06:00=2048").expect("parse");
        assert_eq!(schedule.limit_at(23 * 60), Some(Some(2048 * 1024)));
        assert_eq!(schedule.limit_at(2 * 60), Some(Some(2048 * 1024)));
        assert_eq!(schedule.limit_at(12 * 60), None);
    }

    #[test]
    fn zero_means_unlimited_inside_the_window() {
        let schedule = BandwidthSchedule::parse("00:00-08:00=0").expect("parse");
        assert_eq!(schedule.limit_at(60), Some(None));
    }

    #[test]
    fn several_windows_are_separated_by_commas_or_lines() {
        let schedule =
            BandwidthSchedule::parse("22:00-06:00=1024\n09:00-18:00=256").expect("parse");
        assert_eq!(schedule.windows.len(), 2);
        assert_eq!(schedule.limit_at(10 * 60), Some(Some(256 * 1024)));
        assert_eq!(schedule.limit_at(23 * 60), Some(Some(1024 * 1024)));
    }

    #[test]
    fn invalid_entries_are_reported() {
        assert!(BandwidthSchedule::parse("22:00=100").is_err());
        assert!(BandwidthSchedule::parse("25:00-06:00=100").is_err());
        assert!(BandwidthSchedule::parse("22:00-06:00=fast").is_err());
    }

    #[test]
    fn zero_length_window_never_applies() {
        let schedule = BandwidthSchedule::parse("22:00-22:00=100").expect("parse");
        assert_eq!(schedule.limit_at(22 * 60), None);
        assert_eq!(schedule.limit_at(0), None);
    }
}
