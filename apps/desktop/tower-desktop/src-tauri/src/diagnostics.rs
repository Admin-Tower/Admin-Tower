const RELEASE_LOG_LIMIT: usize = 4096;

/// Persist a fixed description of the outcome. Remote text may embed arbitrary credentials.
pub(crate) fn durable_message(state: &str, message: &str) -> String {
    if message.is_empty() {
        return String::new();
    }
    // Successful checks can name the very conditions used to classify failures.
    match state {
        "successful" => return "Maintenance completed and verification passed.".into(),
        "restored" => return "Recovery was verified on the original release.".into(),
        _ => {}
    }
    let detail = message.to_ascii_lowercase();
    if detail.contains("apt.releases.hashicorp.com") && detail.contains("could not verify") {
        return "APT could not verify a repository signature (apt.releases.hashicorp.com). Review the repository signing key and preview again.".into();
    }
    for category in [
        "DNS failure", "TLS verification failure", "access denied", "release unavailable",
        "index integrity failure", "connection failure", "refresh failed",
    ] {
        if message.starts_with(&format!("APT repository {category} (")) {
            return format!("APT repository {category} (source unavailable). Preview again to identify the failing source.");
        }
    }
    for evidence in [
        "dpkg --audit reported package database problems.",
        "The package database contains an unfinished transaction.",
        "Installed packages have broken dependencies.",
    ] {
        if message.starts_with(evidence) {
            return evidence.into();
        }
    }
    let description = if detail.contains("recovery review required") {
        "Recovery review required. Verify the original host identity, restore history and maintenance records before retrying."
    } else if detail.contains("signature") || detail.contains("no_pubkey") {
        "Repository signature verification failed. Review the repository signing configuration."
    } else if detail.contains("host key") {
        "SSH host-key verification failed. Verify the trusted identity before retrying."
    } else if detail.contains("permission denied") || detail.contains("passwordless sudo") {
        "SSH authentication or privilege verification failed. Review the saved identity and permissions."
    } else if detail.contains("timed out") {
        "A connection or verification check timed out. Refresh the host status."
    } else if detail.contains("application health check failed") {
        "The application health check failed. Review the health status."
    } else if detail.contains("minimum") || detail.contains("healthy peer hosts") {
        "The required number of healthy peers could not be verified."
    } else if detail.contains("failure limit") {
        "The rollout reached the configured failure limit."
    } else if detail.contains("maintenance window") {
        "The maintenance window is closed."
    } else if detail.contains("package database") || detail.contains("dependencies") {
        "The package database or dependency check needs attention. Preview again after resolving it."
    } else {
        match state {
            "launching" | "running" | "monitoring" | "upgrading" | "rebooting" => {
                "Maintenance is in progress."
            }
            "unknown" | "dispatching" | "unconfirmed" => {
                "The outcome is unconfirmed. Refresh remote status."
            }
            "recovery-required" => {
                "Recovery requires operator attention. Review the host and refresh its status."
            }
            "failed" => "Maintenance needs attention. Review the host before retrying.",
            "skipped" => "Maintenance did not start on this host.",
            "ready" => "Review completed.",
            _ => "Review the recorded maintenance status.",
        }
    };
    description.into()
}

/// Keep fixed descriptions of observed installer events. The live stream may
/// include repository credentials, environment variables, or machine details.
pub(crate) fn release_summary(output: &str) -> String {
    let mut events = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let event = if line == "Refreshing current Ubuntu package indexes." {
            "Refreshing current Ubuntu package indexes."
        } else if line.starts_with("Running Ubuntu release upgrader for ") {
            "Ubuntu release installer started."
        } else if line.starts_with("Get:") || line.starts_with("Fetched ") {
            "Downloading package metadata or packages."
        } else if line.starts_with("Unpacking ") {
            "Unpacking packages."
        } else if line.starts_with("Setting up ") {
            "Configuring packages."
        } else if line.starts_with("Processing triggers for ") {
            "Processing package triggers."
        } else if line == "Rebooting to verify the installed release." {
            "Rebooting to verify the installed release."
        } else {
            continue;
        };
        if events.last() != Some(&event) {
            events.push(event);
        }
    }
    let mut size = 0;
    let start = events.iter().rposition(|event| {
        size += event.len() + 1;
        size > RELEASE_LOG_LIMIT
    });
    events[start.map_or(0, |index| index + 1)..].join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_database_evidence_without_remote_details() {
        let evidence = "dpkg --audit reported package database problems.";
        assert_eq!(super::durable_message("failed", &format!("{evidence} private")), evidence);
    }

    use super::*;

    #[test]
    fn durable_diagnostics_preserve_events_without_copying_remote_text() {
        let output = "Refreshing current Ubuntu package indexes.\n\
            Get:4 https://deploy:supersecret@private.example/ubuntu InRelease\n\
            Authorization: Bearer abc123\n\
            -----BEGIN OPENSSH PRIVATE KEY-----\n\
            key-body\n\
            Setting up private-package from 192.0.2.17\n\
            Rebooting to verify the installed release.";
        let result = release_summary(output);
        assert_eq!(result, "Refreshing current Ubuntu package indexes.\nDownloading package metadata or packages.\nConfiguring packages.\nRebooting to verify the installed release.");
        assert!(release_summary(&output.repeat(300)).len() <= RELEASE_LOG_LIMIT);
    }

    #[test]
    fn persisted_messages_keep_categories_and_discard_all_remote_text() {
        for (detail, expected) in [
            ("Permission denied Authorization: Bearer abc123", "authentication"),
            ("Host key failed at deploy:secret@private.example", "host-key"),
            ("The requested service at 192.0.2.17 failed with OPENSSH PRIVATE KEY", "attention"),
            ("APT could not verify a repository signature (apt.releases.hashicorp.com, private.example).", "apt.releases.hashicorp.com"),
        ] {
            let safe = durable_message("failed", detail);
            assert!(safe.contains(expected));
            for secret in ["abc123", "secret@", "private.example", "192.0.2.17", "PRIVATE KEY"] {
                assert!(!safe.contains(secret));
            }
        }
    }
}
