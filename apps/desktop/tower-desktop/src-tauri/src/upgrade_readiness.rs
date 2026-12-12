use crate::{
    ansible, automation,
    inventory::{Host, Result},
    ssh::{self, Environment},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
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
    #[serde(default)]
    checks: std::collections::BTreeMap<String, String>,
    current: String,
    ubuntu: bool,
    #[serde(default)]
    debian12: bool,
    target: Option<String>,
    issues: Vec<Issue>,
    #[serde(rename = "machineId")]
    machine_id: Option<String>,
    #[serde(rename = "sshStartup")]
    ssh_startup: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    checks: std::collections::BTreeMap<String, String>,
    host_id: String,
    host_name: String,
    host_revision: String,
    current: Option<String>,
    target: Option<String>,
    state: &'static str,
    issues: Vec<Issue>,
    ssh_startup: Option<String>,
    application_baseline: Option<&'static str>,
    #[serde(skip)]
    pub(crate) machine_id: Option<String>,
}

pub(crate) fn host_revision(host: &Host, machine_id: Option<&str>) -> String {
    use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
    STANDARD_NO_PAD.encode(Sha256::digest(
        serde_json::to_vec(&(host, machine_id)).expect("serializable host"),
    ))
}

impl Assessment {
    pub(crate) fn matches_identity(&self, revision: &str) -> bool {
        self.machine_id.is_some() && self.host_revision == revision
    }

    pub(crate) fn matches_review(&self, current: &str, target: &str) -> bool {
        self.state == "ready"
            && self.current.as_deref() == Some(current)
            && self.target.as_deref() == Some(target)
    }

    pub(crate) fn review_failure(&self) -> String {
        let detail = self.issues.first().map_or_else(
            || {
                format!(
                    "Current release: {}. Offered target: {}.",
                    self.current.as_deref().unwrap_or("unknown"),
                    self.target.as_deref().unwrap_or("unconfirmed")
                )
            },
            |issue| format!("{} {}", issue.message, issue.next_step),
        );
        format!("The reviewed upgrade is no longer ready. {detail}")
    }
}

fn inspect(host: &Host, env: &Environment) -> Result<Report> {
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let result = ansible::invoke(
        root.path(),
        automation::host_variables(host, &prepared),
        "ansible.builtin.command",
        json!({"argv": ["/usr/bin/python3", "-c", include_str!("upgrade_readiness.py")]}),
        Duration::from_secs(105),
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
    if !report.ubuntu || report.debian12 || report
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
                checks: Default::default(),
                host_id: host.id.clone(),
                host_name: host.settings.name.clone(),
                host_revision: host_revision(host, None),
                current: None,
                target: None,
                state: "unknown",
                machine_id: None,
                ssh_startup: None,
                application_baseline: None,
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
    if let Some(reason) = &host.settings.maintenance_exclusion {
        report.issues.push(Issue {
            severity: "blocked".into(),
            message: format!("Maintenance excluded · {reason}"),
            next_step: "Review the exclusion with the host owner.".into(),
        });
    }
    let mut application_baseline = None;
    report.checks.insert("workload".into(), if host.settings.maintenance_check.is_some() {
        "unknown"
    } else {
        "not-configured"
    }.into());
    if report.ubuntu || report.debian12 {
        if let Some(check) = &host.settings.maintenance_check {
            if let Err(error) = check.run(host, env) {
                report.checks.insert("workload".into(), crate::maintenance_health::outcome(&error).into());
                report.issues.push(Issue {
                    severity: "blocked".into(),
                    message: format!("Application health baseline failed. {error}"),
                    next_step: "Restore the application and check readiness again.".into(),
                });
            } else {
                report.checks.insert("workload".into(), "passed".into());
                application_baseline = Some("passed");
            }
        }
    }
    Assessment {
        host_id: host.id.clone(),
        host_name: host.settings.name.clone(),
        host_revision: host_revision(host, report.machine_id.as_deref()),
        state: state(&report),
        checks: report.checks,
        current: Some(report.current),
        target: report.target,
        issues: report.issues,
        machine_id: report.machine_id,
        ssh_startup: report.ssh_startup,
        application_baseline,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a disposable Ubuntu upgrade VM with trusted loopback SSH"]
    fn disposable_ubuntu_upgrade_readiness() {
        let fixture = std::path::PathBuf::from(
            std::env::var_os("ADMIN_TOWER_UPGRADE_FIXTURE")
                .expect("set the private fixture directory"),
        );
        let host = Host {
            id: uuid::Uuid::new_v4().to_string(),
            settings: crate::inventory::HostInput {
                name: "Disposable Ubuntu upgrade VM".into(),
                address: "127.0.0.1".into(),
                username: "ubuntu".into(),
                port: std::env::var("ADMIN_TOWER_UPGRADE_SSH_PORT")
                    .expect("set the VM SSH forwarding port")
                    .parse()
                    .expect("valid SSH port"),
                authentication: crate::inventory::Authentication::KeyFile {
                    filename: "pilot".into(),
                },
                tags: Vec::new(),
                maintenance_note: None,
                maintenance_exclusion: None,
                console_url: None,
                jump_host: None,
                maintenance_check: None,
            },
        };
        let environment = Environment {
            home: fixture,
            agent_socket: None,
        };
        let report = assess(&host, &environment);
        let result = serde_json::to_value(report).unwrap();
        println!("{result:#}");
        assert_eq!(
            result["state"],
            std::env::var("ADMIN_TOWER_UPGRADE_EXPECT_STATE").expect("set the expected state"),
        );
        assert_eq!(
            result["target"],
            std::env::var("ADMIN_TOWER_UPGRADE_EXPECT_TARGET").expect("set the expected target"),
        );
        if let Ok(blocker) = std::env::var("ADMIN_TOWER_UPGRADE_EXPECT_BLOCKER") {
            assert!(result["issues"].as_array().unwrap().iter().any(|issue| {
                issue["severity"] == "blocked"
                    && issue["message"]
                        .as_str()
                        .unwrap_or_default()
                        .contains(&blocker)
            }));
        }
    }

    #[test]
    fn fleet_probe_fixtures() {
        let status = std::process::Command::new("/usr/bin/python3")
            .args(["-B", "-m", "unittest", "discover", "-s", "tests", "-p", "test_upgrade_readiness.py"])
            .status().unwrap();
        assert!(status.success());
    }

    #[test]
    fn assessment_requires_a_confirmed_target_and_no_failed_checks() {
        let mut report = Report {
            checks: Default::default(),
            current: "Ubuntu".into(),
            ubuntu: true,
            debian12: false,
            target: None,
            issues: vec![],
            machine_id: Some("0123456789abcdef0123456789abcdef".into()),
            ssh_startup: Some("ssh.socket".into()),
        };
        assert_eq!(state(&report), "unknown");
        report.target = Some("26.04 LTS".into());
        assert_eq!(state(&report), "ready");
        report.debian12 = true;
        assert_eq!(state(&report), "blocked");
        report.debian12 = false;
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
