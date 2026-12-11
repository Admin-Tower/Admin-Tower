use crate::{
    ansible, automation,
    inventory::{Host, Result},
    ssh::{self, Environment},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Check {
    Http { target: String },
    Service { target: String },
}

impl Check {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Service { target } if target.len() <= 200 && target.ends_with(".service")
                && target.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && target.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.@:-".contains(&b)) => Ok(()),
            Self::Http { target } if target.len() <= 512
                && target.bytes().all(|b| b.is_ascii_alphanumeric() || b":/.%_~[]-".contains(&b))
                && target.split_once("://").is_some_and(|(scheme, rest)|
                    matches!(scheme, "http" | "https") && !rest.is_empty() && !rest.starts_with('/')) => Ok(()),
            _ => Err("Use an explicit HTTP(S) URL without credentials or query parameters, or a valid systemd .service unit.".into()),
        }
    }

    pub fn run(&self, host: &Host, env: &Environment) -> Result<()> {
        self.validate()?;
        let (kind, target, expected) = match self {
            Self::Service { target } => ("service", target, "active"),
            Self::Http { target } => ("http", target, "healthy"),
        };
        let root = automation::private_root()?;
        let prepared = ssh::prepare(host, env, root.path())?;
        let variables = automation::host_variables(host, &prepared);
        let result = ansible::invoke(
            root.path(),
            variables,
            "ansible.builtin.command",
            json!({"argv": ["/usr/bin/python3", "-c", include_str!("maintenance_health.py"), kind, target]}),
            Duration::from_secs(20),
            &mut |_| {},
        )?;
        let output = result["stdout"].as_str().unwrap_or_default().trim();
        if output == expected {
            Ok(())
        } else {
            Err(format!(
                "{target}: {}",
                if output.is_empty() {
                    "no health result returned"
                } else {
                    output
                }
            ))
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcomes {
    pub baseline: Option<String>,
    pub postflight: Option<String>,
}

pub(crate) fn outcome(error: &str) -> &'static str {
    let detail = error.to_ascii_lowercase();
    if detail.contains("timed out") || detail.contains("timeout") {
        "timed-out"
    } else if detail.contains("permission denied")
        || detail.contains("access denied")
        || detail.contains("authentication")
    {
        "access-denied"
    } else {
        "failed"
    }
}

/// A failed application probe is a known maintenance failure, not an ambiguous dispatch.
pub fn verify(
    host: &Host,
    env: &Environment,
    action: &str,
    run: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let Some(check) = &host.settings.maintenance_check else {
        return run();
    };
    verify_with(action, || check.run(host, env), run)
}

fn verify_with(
    action: &str,
    mut check: impl FnMut() -> Result<()>,
    run: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    if matches!(action, "preview" | "apply") {
        if let Err(error) = check() {
            return Ok(
                json!({"state": "failed", "healthOutcomes": {"baseline": outcome(&error)}, "message": format!("Application health check before maintenance failed. No change was submitted. {error}")}),
            );
        }
    }
    let mut result = run()?;
    if matches!(action, "preview" | "apply") {
        result["healthOutcomes"]["baseline"] = json!("passed");
    }
    if action == "preview" && matches!(result["state"].as_str(), Some("ready")) {
        result["plan"]["applicationBaseline"] = json!("passed");
        let previous = result["message"].as_str().unwrap_or_default();
        result["message"] = json!(format!("{previous} Application health check passed."));
    }
    if result["state"] == "successful" {
        if let Err(error) = check() {
            result["healthOutcomes"]["postflight"] = json!(outcome(&error));
            result["state"] = json!("failed");
            result["message"] = json!(format!("Maintenance completed, but the application health check failed. Remaining hosts were stopped. {error}"));
        } else {
            result["healthOutcomes"]["postflight"] = json!("passed");
            let previous = result["message"].as_str().unwrap_or_default();
            result["message"] = json!(format!("{previous} Application health check passed."));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn precheck_blocks_dispatch_and_postcheck_records_a_known_failure() {
        let review = verify_with(
            "preview",
            || Ok(()),
            || Ok(json!({"state":"ready", "plan":{"os":"Ubuntu"}})),
        )
        .unwrap();
        assert_eq!(review["plan"]["applicationBaseline"], "passed");
        let result = verify_with(
            "apply",
            || Err("HTTP 503".into()),
            || panic!("must not dispatch"),
        )
        .unwrap();
        assert_eq!(result["state"], "failed");
        assert!(result["message"]
            .as_str()
            .unwrap()
            .contains("No change was submitted"));
        let probes = Cell::new(0);
        let result = verify_with(
            "apply",
            || {
                probes.set(probes.get() + 1);
                if probes.get() == 1 {
                    Ok(())
                } else {
                    Err("HTTP 503".into())
                }
            },
            || Ok(json!({"state": "successful", "rebootRequired": true})),
        )
        .unwrap();
        assert_eq!(probes.get(), 2);
        assert_eq!(result["state"], "failed");
        assert_eq!(result["rebootRequired"], true);
        assert!(result["message"].as_str().unwrap().contains("HTTP 503"));
    }

    #[test]
    fn health_outcomes_distinguish_permissions_and_timeout() {
        let denied = verify_with("preview", || Err("Permission denied".into()), || unreachable!()).unwrap();
        assert_eq!(denied["healthOutcomes"]["baseline"], "access-denied");
        let timed_out = verify_with("status", || Err("Operation timed out".into()),
            || Ok(json!({"state": "successful"}))).unwrap();
        assert_eq!(timed_out["healthOutcomes"]["postflight"], "timed-out");
        assert!(timed_out["healthOutcomes"]["baseline"].is_null());
    }

    #[test]
    fn recovery_only_probes_after_a_confirmed_operation() {
        let result = verify_with(
            "status",
            || panic!("must not probe yet"),
            || Ok(json!({"state": "running"})),
        )
        .unwrap();
        assert_eq!(result["state"], "running");
        let result =
            verify_with("status", || Ok(()), || Ok(json!({"state": "successful"}))).unwrap();
        assert_eq!(result["state"], "successful");
        assert!(result["message"]
            .as_str()
            .unwrap()
            .contains("health check passed"));
    }

    #[test]
    fn check_targets_reject_credentials_and_command_arguments() {
        for target in [
            "file:///etc/passwd",
            "http://user:pass@example.org",
            "http://localhost/?secret=1",
            "http://localhost/ a",
        ] {
            assert!(Check::Http {
                target: target.into()
            }
            .validate()
            .is_err());
        }
        assert!(Check::Http {
            target: "http://127.0.0.1:8080/health".into()
        }
        .validate()
        .is_ok());
        assert!(Check::Service {
            target: "--foo.service".into()
        }
        .validate()
        .is_err());
        assert!(Check::Service {
            target: "app@worker.service".into()
        }
        .validate()
        .is_ok());
    }
}
