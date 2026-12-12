use crate::{
    ansible, automation,
    inventory::{self, Host, Result, Store},
    ssh::{self, Environment},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    #[serde(default)]
    transitions: Vec<crate::maintenance_history::Transition>,
    #[serde(default)]
    record_version: u8,
    id: String,
    host: Host,
    current: String,
    target: String,
    approved_at: u64,
    state: String,
    message: String,
    #[serde(default)]
    last_confirmed_step: Option<String>,
    #[serde(default)]
    last_response_at: Option<u64>,
    #[serde(default)]
    connection_lost: bool,
    #[serde(default)]
    recovery_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine_id: Option<String>,
    #[serde(default, skip_deserializing)]
    logs: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    log_summary: String,
    #[serde(default)]
    health_outcomes: crate::maintenance_health::Outcomes,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn journal(store: &Store) -> PathBuf {
    store.directory.join("release-upgrade.json")
}

pub(crate) fn lock(store: &Store) -> Result<File> {
    journal_lock(
        store,
        "release-upgrade.lock",
        "Another release upgrade request is processing. Try refreshing shortly.",
    )
}

pub(crate) fn maintenance_lock(store: &Store) -> Result<File> {
    journal_lock(
        store,
        "maintenance-dispatch.lock",
        "Another maintenance request is being submitted. Try again shortly.",
    )
}

fn journal_lock(store: &Store, name: &str, busy: &str) -> Result<File> {
    inventory::private_dir(&store.directory)?;
    let path = store.directory.join(name);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|e| e.to_string())?;
    inventory::protected_file(&path, true)?;
    // SAFETY: the owned descriptor holds the lock until it is dropped.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(busy.into());
    }
    Ok(file)
}

fn import_legacy(path: &Path, id: &str) -> Result<()> {
    let mut bytes = Vec::new();
    inventory::protected_file(path, true)?.take(64 * 1024 + 1)
        .read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let original: Run = serde_json::from_slice(&bytes)
        .map_err(|_| "Cannot import the original release journal.")?;
    if original.id != id || original.record_version != 0 || bytes.len() > 64 * 1024 {
        return Err("Release journal changed during migration.".into());
    }
    crate::run_records::import_once(path.parent().ok_or("Missing journal directory.")?, "release-upgrade", id, &bytes)
}

fn save(path: &Path, run: &Run, replace: bool) -> Result<()> {
    write_journal(path, run, replace).map_err(crate::run_records::persistence_error)
}

fn write_journal(path: &Path, run: &Run, replace: bool) -> Result<()> {
    let parent = path
        .parent()
        .ok_or("Missing release upgrade journal directory.")?;
    if run.record_version == 0 {
        import_legacy(path, &run.id)?;
    }
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let mut durable = run.clone();
    durable.record_version = 1;
    crate::maintenance_history::record(&mut durable.transitions, &durable.state);
    durable.message = crate::diagnostics::durable_message(&durable.state, &durable.message);
    durable.logs.clear();
    serde_json::to_writer(&mut temporary, &durable).map_err(|e| e.to_string())?;
    temporary
        .flush()
        .and_then(|_| temporary.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    if replace {
        temporary.persist(path)
    } else {
        temporary.persist_noclobber(path)
    }
    .map_err(|e| e.to_string())?;
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|e| e.to_string())
}

pub fn latest(store: &Store) -> Result<Option<Run>> {
    let path = journal(store);
    if matches!(fs::symlink_metadata(&path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(None);
    }
    let file = inventory::protected_file(&path, true)?;
    let run: Run = serde_json::from_reader(file.take(64 * 1024))
        .map_err(|_| "The release upgrade journal could not be read.")?;
    inventory::validate_id(&run.id)?;
    if run.record_version > 1 {
        return Err("Unsupported release record version. Original journal preserved.".into());
    }
    Ok(Some(run))
}

impl Run {
    pub(crate) fn history_entry(&self, host_id: &str) -> Option<crate::maintenance_history::Entry> {
        (self.host.id == host_id).then(|| crate::maintenance_history::Entry {
            id: self.id.clone(),
            action: "release-upgrade",
            archived: false,
            snapshot: Some(crate::maintenance_history::Snapshot::new(&self.host, Some(self.approved_at), false).with_evidence(&self.transitions, &self.health_outcomes)),
            state: self.state.clone(),
            archived_at: Some(self.last_response_at.unwrap_or(self.approved_at)),
        })
    }

    pub(crate) fn conflicts_with(&self, targets: &[Host]) -> bool {
        !self.terminal() && self.host.shares_endpoint_with(targets)
    }

    pub(crate) fn terminal(&self) -> bool {
        crate::maintenance_state::verified(&self.state) || (self.state == "failed" && !self.recovery_required)
    }

    fn remote(&self, env: &Environment, action: &str) -> Result<Value> {
        use std::sync::LazyLock;
        static SOURCE: LazyLock<String> = LazyLock::new(|| {
            format!(
            "import types\nreadiness = types.ModuleType('readiness')\nexec({}, readiness.__dict__)\nreboot = types.ModuleType('reboot')\nexec({}, reboot.__dict__)\n{}",
            json!(include_str!("upgrade_readiness.py")),
            json!(include_str!("ubuntu_reboot.py")),
            include_str!("ubuntu_release_upgrade.py")
        )
        });
        let root = automation::private_root()?;
        let prepared = ssh::prepare(&self.host, env, root.path())?;
        let mut variables = automation::host_variables(&self.host, &prepared);
        variables["ansible_become"] = json!(self.host.settings.username != "root");
        variables["ansible_become_method"] = json!("sudo");
        variables["ansible_become_user"] = json!("root");
        variables["ansible_become_flags"] = json!("-H -S -n");
        let context = match action {
            "launch" => SOURCE.as_str(),
            _ => "",
        };
        let result = ansible::invoke(
            root.path(),
            variables,
            "ansible.builtin.command",
            json!({"argv": ["/usr/bin/python3", "-c", SOURCE.as_str(), action, self.id,
                self.current, self.target, self.approved_at.to_string(), context,
                self.machine_id.as_deref().unwrap_or_default()],
                "expand_argument_vars": false}),
            Duration::from_secs(30),
            &mut |_| {},
        )?;
        let line = result["stdout"]
            .as_str()
            .and_then(|output| output.lines().last())
            .ok_or("Missing release upgrade result.")?;
        serde_json::from_str(line).map_err(|_| "Invalid release upgrade result.".into())
    }

    fn accept(&mut self, result: Value) -> Result<()> {
        let state = result["state"].as_str().ok_or("Missing upgrade state.")?;
        if !matches!(
            state,
            "upgrading" | "rebooting" | "successful" | "failed" | "unknown" | "restored"
        ) {
            return Err("Invalid upgrade state.".into());
        }
        self.state = state.into();
        crate::maintenance_history::record(&mut self.transitions, state);
        self.message = result["message"]
            .as_str()
            .ok_or("Missing upgrade message.")?
            .into();
        let step = result["phase"].as_str().or(match state {
            "upgrading" => Some("submitted"),
            "rebooting" => Some("reboot"),
            "successful" => Some("verified"),
            _ => None,
        });
        if let Some(step) = step {
            self.last_confirmed_step = Some(step.into());
        }
        self.last_response_at = Some(now());
        self.connection_lost = false;
        self.recovery_required = result["recoveryRequired"].as_bool().unwrap_or(false);
        Ok(())
    }

    fn accept_status(
        &mut self,
        result: Result<Value>,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        match result {
            Ok(result) => {
                if let Some(error) = result["error"].as_str() {
                    self.last_response_at = Some(now());
                    self.connection_lost = false;
                    self.state = "unknown".into();
                    self.recovery_required = true;
                    self.message = error.into();
                    return Ok(());
                }
                self.accept(result)?;
                if self.state == "successful" {
                    if let Err(error) = check() {
                        self.health_outcomes.postflight =
                            Some(crate::maintenance_health::outcome(&error).into());
                        self.state = "failed".into();
                        self.last_confirmed_step = Some("booted".into());
                        self.recovery_required = true;
                        self.message = format!(
                            "Ubuntu upgraded, but the application health check failed. {error}"
                        );
                    } else if self.host.settings.maintenance_check.is_some() {
                        self.health_outcomes.postflight = Some("passed".into());
                    }
                }
            }
            Err(error) => {
                self.connection_lost = true;
                use crate::ansible::TransportFailure;
                self.message = match crate::ansible::classify_transport(&error) {
                    TransportFailure::Authentication => "SSH authentication was rejected. Check the saved username, key or agent identity, then refresh status.",
                    TransportFailure::Trust => "SSH could not verify the host key. Verify the host key through the recovery console, then refresh status.",
                    TransportFailure::Timeout => "The upgrade status request timed out. Check network connectivity and whether the host is rebooting, then refresh status.",
                    TransportFailure::Other => "The upgrade status could not be confirmed. Check SSH connectivity or the recovery console, then refresh status.",
                }.into();
            }
        }
        Ok(())
    }

    fn check_health(&self, env: &Environment) -> Result<()> {
        self.host
            .settings
            .maintenance_check
            .as_ref()
            .map_or(Ok(()), |check| check.run(&self.host, env))
    }
}

pub fn start(
    store: &Store,
    env: &Environment,
    id: &str,
    host_revision: &str,
    current: &str,
    target: &str,
    check_maintenance: impl Fn(&Host) -> Result<()>,
) -> Result<Run> {
    let _guard = lock(store)?;
    let previous = latest(store)?;
    if previous.as_ref().is_some_and(|run| !run.terminal()) {
        return Err("An upgrade is unresolved. Refresh its status before starting another.".into());
    }
    let host = store.get(id)?;
    if let Some(reason) = &host.settings.maintenance_exclusion {
        return Err(format!("Host excluded from maintenance · {reason}"));
    }
    check_maintenance(&host)?;
    let assessment = crate::upgrade_readiness::assess(&host, env);
    if assessment.machine_id.is_some() && !assessment.matches_identity(host_revision) {
        return Err(
            "The saved host or remote system identity changed. Check readiness again.".into(),
        );
    }
    if !assessment.matches_review(current, target) {
        return Err(assessment.review_failure());
    }
    if !assessment.matches_identity(host_revision) {
        return Err("Could not verify the remote system identity. Check readiness again.".into());
    }
    if crate::upgrade_readiness::host_revision(&store.get(id)?, assessment.machine_id.as_deref())
        != host_revision
    {
        return Err("The saved host changed. Check readiness again.".into());
    }
    let host_has_health_check = host.settings.maintenance_check.is_some();
    let mut run = Run {
        transitions: Vec::new(),
        record_version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        host,
        current: current.into(),
        target: target.into(),
        approved_at: now(),
        state: "unknown".into(),
        message: "Dispatch is unconfirmed. Refresh status.".into(),
        logs: String::new(),
        log_summary: String::new(),
        health_outcomes: crate::maintenance_health::Outcomes {
            baseline: host_has_health_check.then(|| "passed".into()),
            postflight: None,
        },
        last_confirmed_step: None,
        last_response_at: None,
        connection_lost: false,
        recovery_required: false,
        machine_id: assessment.machine_id,
    };
    crate::maintenance_history::record(&mut run.transitions, &run.state);
    run.last_response_at = Some(now());
    let path = journal(store);
    {
        let _dispatch = maintenance_lock(store)?;
        check_maintenance(&run.host)?;
        if let Some(previous) = &previous {
            if previous.record_version == 0 {
                import_legacy(&path, &previous.id)?;
            }
            crate::maintenance_history::archive_snapshot(
                &store.directory,
                &previous.host.id,
                "release-upgrade",
                &previous.id,
                &previous.state,
                Some(crate::maintenance_history::Snapshot::new(&previous.host, Some(previous.approved_at), false).with_evidence(&previous.transitions, &previous.health_outcomes)),
            )?;
        }
        save(&path, &run, previous.is_some())?;
    }
    match run.remote(env, "launch") {
        Ok(result) => {
            if let Some(error) = result["error"].as_str() {
                run.state = "failed".into();
                run.message = error.into();
            } else {
                run.accept(result)?;
            }
            save(&path, &run, true)?;
        }
        Err(error) => {
            log::warn!("Release upgrade dispatch is unconfirmed: {error}");
        }
    }
    Ok(run)
}

pub fn refresh(store: &Store, env: &Environment) -> Result<Option<Run>> {
    observe(store, env, true)
}

pub(crate) fn observe(store: &Store, env: &Environment, include_logs: bool) -> Result<Option<Run>> {
    let _guard = lock(store)?;
    let Some(mut run) = latest(store)? else {
        return Ok(None);
    };
    if !run.terminal()
        && (run.state != "failed" || run.last_confirmed_step.as_deref() == Some("booted"))
    {
        let reviewed = run.clone();
        run.accept_status(run.remote(env, "status"), || reviewed.check_health(env))?;
    }
    if let Some(result) = include_logs.then(|| run.remote(env, "logs").ok()).flatten() {
        run.logs = result["logs"].as_str().unwrap_or_default().into();
        let summary = crate::diagnostics::release_summary(&run.logs);
        if !summary.is_empty() {
            run.log_summary = summary;
        }
    }
    save(&journal(store), &run, true)?;
    Ok(Some(run))
}

pub fn recover(store: &Store, env: &Environment, id: &str) -> Result<Run> {
    let _guard = lock(store)?;
    let mut run = latest(store)?.ok_or("No release upgrade is recorded.")?;
    if run.id != id || !matches!(run.state.as_str(), "unknown" | "failed") && !run.connection_lost {
        return Err("Refresh the recorded upgrade before verifying recovery.".into());
    }
    if matches!(run.state.as_str(), "successful" | "restored") {
        return Err("This upgrade is already closed.".into());
    }
    run.check_health(env)
        .map_err(|error| format!("The restored application health check failed. {error}"))?;
    let result = run.remote(env, "recover")?;
    if let Some(error) = result["error"].as_str() {
        return Err(error.into());
    }
    if result["state"] != "restored" {
        return Err("The restored host could not be verified.".into());
    }
    run.accept(result)?;
    save(&journal(store), &run, true)?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_worker_checks_approved_identity_and_release() {
        let status = std::process::Command::new("/usr/bin/python3")
            .args([
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "tests",
                "-p",
                "test_ubuntu_release_upgrade.py",
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    #[ignore = "uses the disposable Ubuntu recovery fixture and creates only its recovery record"]
    fn disposable_ubuntu_upgrade_recovery() {
        let fixture = PathBuf::from(std::env::var_os("ADMIN_TOWER_RECOVERY_FIXTURE").unwrap());
        let env = Environment {
            home: fixture.clone(),
            agent_socket: None,
        };
        let store = Store {
            directory: fixture.join("inventory"),
        };
        let mut run = latest(&store).unwrap().unwrap();
        let expected = std::env::var("ADMIN_TOWER_RECOVERY_EXPECT").unwrap();
        let id = run.id.clone();
        if expected == "restored" {
            run = recover(&store, &env, &id).unwrap();
            assert!(run.terminal());
        } else if expected == "restore-blocked" {
            let error = recover(&store, &env, &id).err().unwrap();
            assert!(error.contains("interrupted installer record"), "{error}");
            assert!(!latest(&store).unwrap().unwrap().terminal());
            return;
        } else {
            let last_response = run.last_response_at;
            run = refresh(&store, &env).unwrap().unwrap();
            assert!(!run.terminal());
            if expected == "unreachable" {
                assert!(run.connection_lost);
                assert_eq!(run.last_response_at, last_response);
                assert_eq!(run.last_confirmed_step.as_deref(), Some("reboot"));
                return;
            }
            assert!(!run.connection_lost);
            assert!(run.last_response_at.is_some());
            if expected == "failed" {
                assert!(run.recovery_required);
                assert_eq!(run.last_confirmed_step.as_deref(), Some("booted"));
                assert!(
                    run.message.contains("application health check failed"),
                    "{}",
                    run.message
                );
            }
        }
        assert_eq!(run.state, expected, "{}", run.message);
        assert_eq!(run.id, id);
    }

    #[test]
    #[ignore = "installs a release on the disposable loopback upgrade VM"]
    fn disposable_ubuntu_upgrade_execution() {
        use crate::inventory::{Authentication, HostInput};
        use std::os::unix::fs::PermissionsExt;
        let fixture = PathBuf::from(std::env::var_os("ADMIN_TOWER_UPGRADE_FIXTURE").unwrap());
        let store = Store {
            directory: tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in(&fixture)
                .unwrap()
                .keep(),
        };
        let env = Environment {
            home: fixture,
            agent_socket: None,
        };
        let host = store
            .save(
                None,
                HostInput {
                    name: "Disposable Ubuntu upgrade VM".into(),
                    address: "127.0.0.1".into(),
                    username: "ubuntu".into(),
                    port: std::env::var("ADMIN_TOWER_UPGRADE_SSH_PORT")
                        .unwrap()
                        .parse()
                        .unwrap(),
                    authentication: Authentication::KeyFile {
                        filename: "pilot".into(),
                    },
                    tags: Vec::new(),
                    maintenance_note: None,
                    maintenance_exclusion: None,
                    console_url: None,
                    jump_host: None,
                    maintenance_check: Some(crate::maintenance_health::Check::Service {
                        target: "systemd-networkd.service".into(),
                    }),
                },
            )
            .unwrap();
        let current = std::env::var("ADMIN_TOWER_UPGRADE_CURRENT").unwrap();
        let target = std::env::var("ADMIN_TOWER_UPGRADE_EXPECT_TARGET").unwrap();
        let assessment = crate::upgrade_readiness::assess(&host, &env);
        let revision =
            crate::upgrade_readiness::host_revision(&host, assessment.machine_id.as_deref());
        let run = start(&store, &env, &host.id, &revision, &current, &target, |_| {
            Ok(())
        })
        .unwrap();
        println!("{}: {}", run.id, run.message);
        assert_eq!(run.state, "upgrading");
        assert!(start(
            &store,
            &env,
            &host.id,
            &revision,
            &current,
            &target,
            |_| Ok(())
        )
        .is_err());
        let mut saw_logs = false;
        for _ in 0..180 {
            std::thread::sleep(Duration::from_secs(5));
            let run = refresh(&store, &env).unwrap().unwrap();
            println!("{}: {}", run.state, run.message);
            saw_logs |= !run.logs.is_empty();
            if run.terminal() {
                assert_eq!(run.state, "successful", "{}", run.logs);
                assert!(saw_logs, "the running upgrader never exposed log output");
                return;
            }
        }
        panic!("No terminal upgrade outcome was observed");
    }

    #[test]
    fn release_import_resumes_after_snapshot_before_journal_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let store = Store { directory: temp.path().into() };
        let path = journal(&store);
        let id = uuid::Uuid::new_v4().to_string();
        let legacy = json!({
            "id": id, "approvedAt": 17, "state": "unknown", "message": "",
            "current": "24.04", "target": "26.04", "lastConfirmedStep": "submitted",
            "host": {"id": uuid::Uuid::new_v4().to_string(), "settings": {
                "name": "Fixture", "address": "192.0.2.1", "username": "ubuntu", "port": 22,
                "authentication": {"kind": "keyFile", "filename": "test"}
            }}
        });
        let mut file = tempfile::NamedTempFile::new_in(temp.path()).unwrap();
        serde_json::to_writer(&mut file, &legacy).unwrap();
        file.persist(&path).unwrap();
        import_legacy(&path, &id).unwrap();
        let mut run = latest(&store).unwrap().unwrap();
        run.state = "restored".into();
        save(&path, &run, true).unwrap();
        let restored = latest(&store).unwrap().unwrap();
        assert_eq!(restored.record_version, 1);
        assert_eq!(restored.id, id);
        assert_eq!(restored.approved_at, 17);
        assert_eq!(restored.state, "restored");
        assert_eq!(restored.last_confirmed_step.as_deref(), Some("submitted"));
        let backup = temp.path().join(format!("maintenance-runs/imported-v1/release-upgrade-{id}.json"));
        assert_eq!(fs::read(backup).unwrap(), serde_json::to_vec(&legacy).unwrap());
    }

    #[test]
    fn upgrade_status_distinguishes_timeout_authentication_and_missing_record() {
        let mut run: Run = serde_json::from_value(json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "host": {"id": uuid::Uuid::new_v4().to_string(), "settings": {
                "name": "Ubuntu", "address": "192.0.2.1", "username": "ubuntu", "port": 22,
                "authentication": {"kind": "keyFile", "filename": "test"}
            }},
            "current": "Ubuntu 24.04.5 LTS", "target": "26.04.1 LTS", "approvedAt": 0,
            "state": "upgrading", "message": "", "lastResponseAt": 1
        }))
        .unwrap();
        for (error, message, action) in [
            (
                "ssh: connect to host 192.0.2.1 port 22: Connection timed out",
                "timed out",
                "network connectivity",
            ),
            (
                "ubuntu@192.0.2.1: Permission denied (publickey).",
                "authentication was rejected",
                "agent identity",
            ),
        ] {
            run.accept_status(Err(error.into()), || unreachable!())
                .unwrap();
            assert!(run.connection_lost);
            assert_eq!(run.last_response_at, Some(1));
            assert!(run.message.contains(message) && run.message.contains(action));
        }
        run.accept_status(Ok(json!({
                "state": "unknown",
                "recoveryRequired": true,
                "message": "The host has no record of this upgrade. Verify the original release before closing the run."
            })), || unreachable!()).unwrap();
        assert!(!run.connection_lost);
        assert_eq!(run.state, "unknown");
        assert!(run.last_response_at.unwrap() > 1);
        assert!(run.message.contains("Verify the original release"));
        assert!(run.recovery_required && !run.terminal());
    }
}
