//! Update-checker animation decisions.
//!
//! The checker itself stays fully asynchronous (service commands only);
//! these helpers map each [`UpdateUiState`] to its motion treatment so the
//! states are visually distinct: spinner while checking/verifying,
//! indeterminate bar while installing, smoothed determinate progress while
//! downloading (the smoothing value lives in `AppAnimations::update`).

use crate::app::UpdateUiState;

/// Stable key for state-transition animations (unique per state so GPUI
/// restarts the entrance when the updater moves between phases).
pub(crate) fn state_key(state: &UpdateUiState) -> &'static str {
    match state {
        UpdateUiState::Idle => "idle",
        UpdateUiState::Checking => "checking",
        UpdateUiState::UpToDate => "up-to-date",
        UpdateUiState::Available => "available",
        UpdateUiState::Downloading => "downloading",
        UpdateUiState::Verifying => "verifying",
        UpdateUiState::Ready => "ready",
        UpdateUiState::Installing => "installing",
        UpdateUiState::Failed => "failed",
    }
}

/// Phases that show the circular spinner (no byte progress exists yet).
pub(crate) fn uses_spinner(state: &UpdateUiState) -> bool {
    matches!(state, UpdateUiState::Checking | UpdateUiState::Verifying)
}

/// Phases that show the indeterminate sweep bar (work happening, no total).
pub(crate) fn uses_indeterminate(state: &UpdateUiState) -> bool {
    matches!(state, UpdateUiState::Installing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spinner_only_while_checking_or_verifying() {
        assert!(uses_spinner(&UpdateUiState::Checking));
        assert!(uses_spinner(&UpdateUiState::Verifying));
        assert!(!uses_spinner(&UpdateUiState::Downloading));
        assert!(!uses_spinner(&UpdateUiState::Installing));
        assert!(!uses_spinner(&UpdateUiState::Idle));
    }

    #[test]
    fn indeterminate_only_while_installing() {
        assert!(uses_indeterminate(&UpdateUiState::Installing));
        assert!(!uses_indeterminate(&UpdateUiState::Downloading));
        assert!(!uses_indeterminate(&UpdateUiState::Ready));
    }

    #[test]
    fn state_keys_are_unique() {
        let states = [
            UpdateUiState::Idle,
            UpdateUiState::Checking,
            UpdateUiState::UpToDate,
            UpdateUiState::Available,
            UpdateUiState::Downloading,
            UpdateUiState::Verifying,
            UpdateUiState::Ready,
            UpdateUiState::Installing,
            UpdateUiState::Failed,
        ];
        let keys: Vec<&str> = states.iter().map(state_key).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len());
    }
}
