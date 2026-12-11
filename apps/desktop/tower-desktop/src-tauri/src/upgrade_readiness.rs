use crate::{
    ansible, automation,
    inventory::{Host, Result},
    ssh::{self, Environment},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    severity: String,
    message: String,
    next_step: String,
}

#[derive(Deserialize)]
struct Report {
    current: String,
    ubuntu: bool,
    target: Option<String>,
    issues: Vec<Issue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    host_id: String,
    host_name: String,
    current: Option<String>,
    target: Option<String>,
    state: &'static str,
    issues: Vec<Issue>,
}

fn inspect(host: &Host, env: &Environment) -> Result<Report> {
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let result = ansible::invoke(
        root.path(),
        automation::host_variables(host, &prepared),
        "ansible.builtin.command",
        json!({"argv": ["/usr/bin/python3", "-c", include_str!("upgrade_readiness.py")]}),
        Duration::from_secs(85),
        &mut |_| {},
    )?;
    serde_json::from_str(
        result["stdout"]
            .as_str()
            .ok_or("Missing readiness result.")?,
    )
    .map_err(|_| "Invalid readiness result.".into())
}

fn state(report: &Report) -> &'static str {
    if report
        .issues
        .iter()
        .any(|issue| issue.severity == "blocked")
    {
        "blocked"
    } else if report.target.is_none() || !report.issues.is_empty() {
        "unknown"
    } else {
        "ready"
    }
}

pub fn assess(host: &Host, env: &Environment) -> Assessment {
    let mut report = match inspect(host, env) {
        Ok(report) => report,
        Err(_) => {
            return Assessment {
                host_id: host.id.clone(),
                host_name: host.settings.name.clone(),
                current: None,
                target: None,
                state: "unknown",
                issues: vec![Issue {
                    severity: "unknown".into(),
                    message: "Could not collect upgrade readiness through Ansible.".into(),
                    next_step:
                        "Run Ping and check SSH, Python and Ansible availability before retrying."
                            .into(),
                }],
            };
        }
    };
    if report.ubuntu {
        if let Some(check) = &host.settings.maintenance_check {
            if let Err(error) = check.run(host, env) {
                report.issues.push(Issue {
                    severity: "blocked".into(),
                    message: format!("Application health baseline failed. {error}"),
                    next_step: "Restore the application and check readiness again.".into(),
                });
            }
        }
    }
    Assessment {
        host_id: host.id.clone(),
        host_name: host.settings.name.clone(),
        state: state(&report),
        current: Some(report.current),
        target: report.target,
        issues: report.issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assessment_requires_a_confirmed_target_and_no_failed_checks() {
        let mut report = Report {
            current: "Ubuntu".into(),
            ubuntu: true,
            target: None,
            issues: vec![],
        };
        assert_eq!(state(&report), "unknown");
        report.target = Some("26.04 LTS".into());
        assert_eq!(state(&report), "ready");
        report.issues.push(Issue {
            severity: "unknown".into(),
            message: "Probe unavailable".into(),
            next_step: "Retry".into(),
        });
        assert_eq!(state(&report), "unknown");
        report.issues.push(Issue {
            severity: "blocked".into(),
            message: "Reboot required".into(),
            next_step: "Review reboot".into(),
        });
        assert_eq!(state(&report), "blocked");
    }
}
