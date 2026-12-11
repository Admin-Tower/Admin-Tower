const RELEASE_LOG_LIMIT: usize = 4096;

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
}
