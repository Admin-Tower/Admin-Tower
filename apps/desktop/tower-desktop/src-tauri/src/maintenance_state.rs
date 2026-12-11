pub(crate) fn unresolved(state: &str) -> bool {
    matches!(state, "launching" | "running" | "unknown")
}

pub(crate) fn reserves_host(state: &str, active: bool) -> bool {
    unresolved(state) || (active && matches!(state, "waiting" | "ready"))
}

pub(crate) fn after_interruption(
    state: &str,
    applying: bool,
) -> Option<(&'static str, &'static str)> {
    match state {
        "launching" | "running" => Some(("unknown", "The desktop stopped monitoring.")),
        "waiting" => Some(("failed", "Preview interrupted. Preview again.")),
        "ready" if applying => Some(("skipped", "Not started; rollout interrupted.")),
        _ => None,
    }
}

pub(crate) fn verified(state: &str) -> bool {
    matches!(state, "successful" | "restored")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_preserves_terminal_states_and_reserves_unconfirmed_hosts() {
        for state in ["launching", "running", "unknown"] {
            assert!(reserves_host(state, false));
        }
        assert_eq!(
            after_interruption("running", true).map(|row| row.0),
            Some("unknown")
        );
        assert_eq!(
            after_interruption("waiting", false).map(|row| row.0),
            Some("failed")
        );
        assert_eq!(
            after_interruption("ready", true).map(|row| row.0),
            Some("skipped")
        );
        assert_eq!(after_interruption("ready", false), None);
        for state in ["successful", "restored", "failed", "skipped"] {
            assert!(!reserves_host(state, true));
            assert_eq!(after_interruption(state, true), None);
        }
        assert!(verified("restored"));
        assert!(!verified("unknown"));
    }
}
