//! Shared bounded Ansible module execution with live output.
use crate::{
    automation,
    inventory::{self, Result},
};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(crate) fn check_maintenance_transport(root: &Path, variables: &Value) -> Result<()> {
    retry_transport(|| {
        invoke(
            root,
            variables.clone(),
            "ansible.builtin.raw",
            json!({"_raw_params": "/bin/true"}),
            Duration::from_secs(22),
            &mut |_| {},
        )
        .map(|_| ())
    })
}

fn retry_transport(mut probe: impl FnMut() -> Result<()>) -> Result<()> {
    match probe() {
        Err(error) if transient_transport(&error) => {
            thread::sleep(Duration::from_millis(250));
            probe()
        }
        outcome => outcome,
    }
}

fn transient_transport(error: &str) -> bool {
    let message = error.to_ascii_lowercase();
    [
        "connection timed out",
        "connection reset by peer",
        "connection refused",
        "no route to host",
        "temporary failure in name resolution",
    ]
    .iter()
    .any(|reason| message.contains(reason))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransportFailure {
    Trust,
    Authentication,
    Timeout,
    Other,
}

pub(crate) fn classify_transport(detail: &str) -> TransportFailure {
    if crate::ssh::trust_guidance(detail).is_some() {
        return TransportFailure::Trust;
    }
    let diagnostic = detail.to_ascii_lowercase();
    if [
        "permission denied (",
        "authentication failed",
        "no supported authentication methods",
        "too many authentication failures",
    ]
    .iter()
    .any(|marker| diagnostic.contains(marker))
    {
        TransportFailure::Authentication
    } else if diagnostic.contains("timed out") {
        TransportFailure::Timeout
    } else {
        TransportFailure::Other
    }
}

pub(crate) fn operator_diagnostic(detail: &str) -> String {
    let guidance = match classify_transport(detail) {
        TransportFailure::Trust => crate::ssh::trust_guidance(detail),
        TransportFailure::Authentication => Some("SSH authentication was rejected. Check the saved username, key or agent identity."),
        TransportFailure::Timeout => Some("The transport timed out. Check connectivity and refresh the host status before retrying."),
        TransportFailure::Other => None,
    };
    guidance
        .map_or_else(
            || detail.to_owned(),
            |message| format!("{message}\n{detail}"),
        )
        .trim()
        .chars()
        .take(8000)
        .collect()
}

pub(crate) fn invoke(
    root: &Path,
    variables: Value,
    module: &str,
    args: Value,
    limit: Duration,
    logs: &mut dyn FnMut(String),
) -> Result<Value> {
    invoke_cancellable(root, variables, module, args, limit, logs, &|| false)
}

pub(crate) fn invoke_cancellable(
    root: &Path,
    variables: Value,
    module: &str,
    args: Value,
    limit: Duration,
    logs: &mut dyn FnMut(String),
    cancelled: &dyn Fn() -> bool,
) -> Result<Value> {
    if cancelled() {
        return Err("Scan cancelled.".into());
    }
    fs::write(
        root.join("inventory.json"),
        serde_json::to_vec(&json!({"all":{"hosts":{"target":variables}}})).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    let tree = root.join(uuid::Uuid::new_v4().to_string());
    inventory::private_dir(&tree)?;
    let output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut command = automation::context(root)?;
    let mut process = automation::Process(
        command
            .args([
                "target",
                "-i",
                "inventory.json",
                "-m",
                module,
                "-a",
                &args.to_string(),
                "-vvv",
                "-T",
                "15",
                "--tree",
            ])
            .arg(&tree)
            .stdout(output.try_clone().map_err(|e| e.to_string())?)
            .stderr(output.try_clone().map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|_| {
                "Cannot run /usr/bin/ansible. Install ansible-core outside Admin-Tower."
            })?,
    );
    let started = Instant::now();
    let status = loop {
        if cancelled() {
            return Err("Scan cancelled.".into());
        }
        if output.metadata().map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
            return Err(
                "Ansible output exceeded the limit. Refresh the host before retrying.".into(),
            );
        }
        logs(automation::log_tail(&output)?);
        if let Some(status) = process.0.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if started.elapsed() > limit {
            return Err(
                "Ansible monitoring timed out. Refresh the host before considering another action."
                    .into(),
            );
        }
        thread::sleep(Duration::from_millis(150));
    };
    drop(process);
    logs(automation::log_tail(&output)?);
    let mut bytes = Vec::new();
    File::open(tree.join("target"))
        .map_err(|_| "Ansible did not return a result. Refresh the host if dispatch was started.")?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("Oversized Ansible result.".into());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid Ansible result.")?;
    if !status.success()
        || value["failed"] == true
        || value["unreachable"] == true
        || value["rc"].as_i64().is_some_and(|rc| rc != 0)
    {
        let message = value["msg"]
            .as_str()
            .or(value["stdout"].as_str())
            .unwrap_or("Ansible operation could not be verified. Refresh the host.");
        let stderr = value["stderr"].as_str().unwrap_or_default();
        let detail = format!("{message}\n{stderr}");
        return Err(operator_diagnostic(&detail));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_trust_authentication_timeout_and_remote_permissions() {
        for (detail, category) in [
            ("Host key verification failed.", TransportFailure::Trust),
            (
                "operator@server: Permission denied (publickey).",
                TransportFailure::Authentication,
            ),
            ("SSH connection timed out", TransportFailure::Timeout),
            ("mkdir: Permission denied", TransportFailure::Other),
        ] {
            assert!(classify_transport(detail) == category, "{detail}");
            assert!(operator_diagnostic(detail).ends_with(detail));
        }
    }

    #[test]
    fn retries_only_transient_pre_dispatch_probes_once() {
        let mut attempts = 0;
        retry_transport(|| {
            attempts += 1;
            if attempts == 1 {
                Err("ssh: Connection reset by peer".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(attempts, 2);

        for error in [
            "Permission denied",
            "Host key verification failed",
            "Ansible monitoring timed out",
        ] {
            attempts = 0;
            assert!(retry_transport(|| {
                attempts += 1;
                Err(error.into())
            })
            .is_err());
            assert_eq!(attempts, 1);
        }

        attempts = 0;
        assert!(retry_transport(|| {
            attempts += 1;
            Err("ssh: Connection refused".into())
        })
        .is_err());
        assert_eq!(attempts, 2);
    }
}
