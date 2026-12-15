//! Toast (notice) lifecycle timing: entrance, idle, exit.
//!
//! Pure phase calculation so the render path stays declarative and the
//! timing rules are unit-testable. Wall-clock ages come from the app's
//! 120 ms poll tick; the visual interpolation itself runs through GPUI
//! animations keyed per notice (see `render_notices`).

use std::time::Duration;

use pdm_ui::motion;

/// Visual phase of a notice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticePhase {
    /// Sliding/fading in (values are 0..1 progress, already eased shapes
    /// are applied by the renderer; here we only classify).
    Entering,
    /// Fully visible.
    Visible,
    /// Fading/sliding out after dismissal or expiry.
    Exiting,
    /// Exit finished; the notice should be removed.
    Gone,
}

/// Classify a notice from its age and optional exit age.
pub fn phase(age: Duration, exit_age: Option<Duration>, reduced_motion: bool) -> NoticePhase {
    if reduced_motion && exit_age.is_none() {
        return NoticePhase::Visible;
    }
    if let Some(exit_age) = exit_age {
        let exit_ms = if reduced_motion { 1 } else { motion::BASE_MS };
        return if exit_age.as_millis() >= exit_ms as u128 {
            NoticePhase::Gone
        } else {
            NoticePhase::Exiting
        };
    }
    let enter_ms = if reduced_motion { 1 } else { motion::TOAST_MS };
    if age.as_millis() < enter_ms as u128 {
        NoticePhase::Entering
    } else {
        NoticePhase::Visible
    }
}

/// How long a notice stays before it begins exiting on its own.
pub const NOTICE_LIFETIME: Duration = Duration::from_secs(6);

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn entrance_window() {
        assert_eq!(phase(ms(0), None, false), NoticePhase::Entering);
        assert_eq!(phase(ms(100), None, false), NoticePhase::Entering);
        assert_eq!(phase(ms(500), None, false), NoticePhase::Visible);
    }

    #[test]
    fn reduced_motion_skips_entrance_and_exit() {
        assert_eq!(phase(ms(0), None, true), NoticePhase::Visible);
        assert_eq!(phase(ms(1000), Some(ms(0)), true), NoticePhase::Exiting);
        assert_eq!(phase(ms(1000), Some(ms(5)), true), NoticePhase::Gone);
    }

    #[test]
    fn exit_progresses_to_gone() {
        assert_eq!(phase(ms(1000), Some(ms(0)), false), NoticePhase::Exiting);
        assert_eq!(phase(ms(1000), Some(ms(100)), false), NoticePhase::Exiting);
        assert_eq!(phase(ms(1000), Some(ms(500)), false), NoticePhase::Gone);
    }
}
