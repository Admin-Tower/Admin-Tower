//! Reviewed Ubuntu reboots with durable dispatch and observation-only recovery.
use crate::ansible::invoke;
use crate::{
    automation,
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
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const JOURNAL: &str = "reboots.json";
const LIMIT: u64 = 4 * 1024 * 1024;
const HELPER: &str = include_str!("ubuntu_reboot.py");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_baseline: Option<String>,
    pub boot_id: String,
    pub requested_by: Vec<String>,
    #[serde(default)]
    pub ssh_startup: String,
    pub os: String,
    pub created_at: u64,
    pub failed_services: Vec<String>,
    #[serde(default)]
    pub kernel: Option<String>,
    #[serde(default)]
    pub uptime_seconds: Option<u64>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostResult {
    #[serde(default)]
    pub recovery_timed_out: bool,
    #[serde(default)]
    pub(crate) transitions: Vec<crate::maintenance_history::Transition>,
    #[serde(default)]
    pub(crate) health_outcomes: crate::maintenance_health::Outcomes,
    pub host: Host,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<u64>,
    pub state: String,
    pub message: String,
    pub plan: Option<Plan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_boot: Option<Plan>,
    pub boot_id: String,
    pub reboot_required: bool,
    #[serde(default)]
    pub logs: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    #[serde(default)]
    pub excluded: Vec<inventory::Exclusion>,
    #[serde(default, skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    #[serde(default)]
    record_version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_kernel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) minimum_healthy: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window: Option<crate::maintenance_window::Window>,
    pub id: String,
    pub target_label: String,
    pub phase: String,
    pub active: bool,
    pub stop_requested: bool,
    pub results: Vec<HostResult>,
}
impl Run {
    pub(crate) fn conflicts_with(&self, targets: &[Host]) -> bool {
        self.results.iter().any(|result| {
            let reserved = crate::maintenance_state::reserves_host(&result.state, self.active);
            reserved && result.host.shares_endpoint_with(targets)
        })
    }

    pub(crate) fn unresolved(&self) -> bool {
        self.results
            .iter()
            .any(|r| crate::maintenance_state::unresolved(&r.state))
    }
    fn recover(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        self.stop_requested = true;
        for result in &mut self.results {
            if let Some((state, message)) =
                crate::maintenance_state::after_interruption(&result.state, self.phase == "apply")
            {
                crate::maintenance_history::record(&mut result.transitions, &result.state);
                result.state = state.into();
                crate::maintenance_history::record(&mut result.transitions, &result.state);
                result.message = if state == "unknown" {
                    format!("{message} Refresh remote status before another reboot.")
                } else {
                    message.into()
                };
            }
        }
        self.phase = "finished".into();
    }
}
#[derive(Default)]
struct Session {
    run: Option<Run>,
    lock: Option<File>,
    closing: bool,
    persistence_error: Option<String>,
    recovery_pending: bool,
}
#[derive(Default)]
pub struct Reboots {
    session: Arc<Mutex<Session>>,
}

fn save(directory: &Path, run: &Run) -> Result<()> {
    write_journal(directory, run).map_err(crate::run_records::persistence_error)
}

fn write_journal(directory: &Path, run: &Run) -> Result<()> {
    // Live output is session-only; keep the durable reboot journal bounded.
    let mut durable = run.clone();
    for result in &mut durable.results {
        result.message = crate::diagnostics::durable_message(&result.state, &result.message);
        result.logs.clear();
    }
    let bytes = serde_json::to_vec(&durable).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Reboot results exceed the journal size limit.".into());
    }
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(directory.join(JOURNAL))
        .map_err(|e| e.to_string())?;
    File::open(directory)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
fn acquire(session: &mut Session, directory: &Path) -> Result<bool> {
    if let Some(error) = &session.persistence_error {
        return Err(error.clone());
    }
    if session.lock.is_some() {
        return Ok(true);
    }
    inventory::private_dir(directory)?;
    let lock_path = directory.join("reboots.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&lock_path)
        .map_err(|e| e.to_string())?;
    inventory::protected_file(&lock_path, true)?;
    // SAFETY: the file remains owned by this Session for the entire app lifetime.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            return Ok(false);
        }
        return Err(error.to_string());
    }
    if let Some(mut run) = read_journal(directory, false)? {
        run.recover();
        session.recovery_pending = run.unresolved();
        save(directory, &run)?;
        session.run = Some(run);
    }
    session.lock = Some(lock);
    Ok(true)
}

fn initialize(session: &mut Session, directory: &Path) -> Result<()> {
    if !acquire(session, directory)? {
        return Err("Reboots are managed by another Admin-Tower instance.".into());
    }
    Ok(())
}

fn read_journal(directory: &Path, read_only: bool) -> Result<Option<Run>> {
    let path = directory.join(JOURNAL);
    if path.try_exists().map_err(|e| e.to_string())? {
        let mut bytes = Vec::new();
        inventory::protected_file(&path, true)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("Reboot journal is too large; preserved for recovery.".into());
        }
        let mut run: Run = serde_json::from_slice(&bytes)
            .map_err(|_| "Cannot read reboot journal; preserved for recovery.")?;
        inventory::validate_id(&run.id)?;
        for result in &run.results {
            inventory::validate_host(&result.host.settings)?;
        }
        match run.record_version {
            0 if read_only => {}
            0 => {
                crate::run_records::import_once(directory, "reboot", &run.id, &bytes)?;
                run.record_version = 1;
            }
            1 => {}
            _ => return Err("Unsupported maintenance record version. Original journal preserved.".into()),
        }
        run.read_only = read_only;
        return Ok(Some(run));
    }
    Ok(None)
}
impl Reboots {
    pub fn latest_with_recovery(&self, store: &Store, env: &Environment) -> Result<Option<Run>> {
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        if !acquire(&mut session, &store.directory)? {
            return read_journal(&store.directory, true);
        }
        if session.recovery_pending && !session.closing {
            if let Some(mut run) = session
                .run
                .clone()
                .filter(|run| !run.active && run.unresolved())
            {
                run.active = true;
                save(&store.directory, &run)?;
                session.run = Some(run);
                session.recovery_pending = false;
                self.spawn(&mut session, store.directory.clone(), env.clone(), "status")?;
            }
        }
        Ok(session.run.clone())
    }

    pub fn inspect(&self, store: &Store) -> Result<Option<Run>> {
        let session = self.session.lock().map_err(|_| "Run unavailable.")?;
        if session.lock.is_some() {
            return Ok(session.run.clone());
        }
        read_journal(&store.directory, true)
    }

    pub fn latest(&self, store: &Store) -> Result<Option<Run>> {
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        initialize(&mut session, &store.directory)?;
        Ok(session.run.clone())
    }
    pub fn preview(
        &self,
        store: &Store,
        env: &Environment,
        target_label: String,
        hosts: Vec<Host>,
    ) -> Result<Run> {
        self.preview_with_kernel(store, env, target_label, hosts, None)
    }

    pub(crate) fn preview_with_kernel(
        &self,
        store: &Store,
        env: &Environment,
        target_label: String,
        hosts: Vec<Host>,
        expected_kernel: Option<String>,
    ) -> Result<Run> {
        if expected_kernel.is_some() && hosts.len() != 1 {
            return Err("A kernel reboot verification requires one reviewed host.".into());
        }
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        initialize(&mut session, &store.directory)?;
        if session.closing
            || session
                .run
                .as_ref()
                .is_some_and(|r| r.active || r.unresolved())
        {
            return Err("A reboot is active or unconfirmed. Refresh its status first.".into());
        }
        let (hosts, excluded) = inventory::maintenance_targets(hosts)?;
        if let Some(previous) = &session.run {
            for result in &previous.results {
                crate::maintenance_history::archive_snapshot(
                    &store.directory,
                    &result.host.id,
                    "reboot",
                    &previous.id,
                    &result.state,
                    Some(crate::maintenance_history::Snapshot::new(
                        &result.host,
                        previous.approved_at,
                        false,
                    ).with_evidence(&result.transitions, &result.health_outcomes)),
                )?;
            }
        }
        let run = Run {
            excluded,
            read_only: false,
            record_version: 1,
            approved_at: None,
            expected_kernel,
            minimum_healthy: None,
            window: None,
            id: uuid::Uuid::new_v4().to_string(),
            target_label,
            phase: "preview".into(),
            active: true,
            stop_requested: false,
            results: hosts
                .into_iter()
                .map(|host| HostResult {
                    recovery_timed_out: false,
                    transitions: Vec::new(),
                    health_outcomes: Default::default(),
                    observed_at: None,
                    host,
                    state: "waiting".into(),
                    message: String::new(),
                    plan: None,
                    observed_boot: None,
                    boot_id: String::new(),
                    reboot_required: false,
                    logs: String::new(),
                })
                .collect(),
        };
        save(&store.directory, &run)?;
        session.run = Some(run.clone());
        self.spawn(
            &mut session,
            store.directory.clone(),
            env.clone(),
            "preview",
        )?;
        Ok(run)
    }
    pub fn apply(
        &self,
        store: &Store,
        env: &Environment,
        id: &str,
        window: Option<crate::maintenance_window::Window>,
        minimum_healthy: Option<usize>,
    ) -> Result<Run> {
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        initialize(&mut session, &store.directory)?;
        if session.closing {
            return Err("Application is closing.".into());
        }
        let mut run = session.run.clone().ok_or("Preview reboots first.")?;
        store.verify_exclusions(&run.excluded)?;
        if run.results.iter().any(|r| r.host.settings.maintenance_exclusion.is_some()) {
            return Err("Target excluded from maintenance. Preview again.".into());
        }
        if run.id != id
            || run.active
            || run.phase != "review"
            || run.results.iter().any(|r| r.state != "ready")
        {
            return Err("A complete, successful preview is required.".into());
        }
        let minimum_healthy = if run.results.len() > 1 {
            let minimum = minimum_healthy.unwrap_or(1);
            if !(1..run.results.len()).contains(&minimum) {
                return Err(
                    "The minimum healthy count must leave one selected host free to reboot.".into(),
                );
            }
            if run.results.iter().enumerate().any(|(index, result)| {
                run.results[..index].iter().any(|other| {
                    result
                        .host
                        .shares_endpoint_with(std::slice::from_ref(&other.host))
                })
            }) {
                return Err("Rolling reboots require distinct SSH endpoints.".into());
            }
            Some(minimum)
        } else {
            None
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        for result in &run.results {
            let current = store.get(&result.host.id)?;
            if serde_json::to_value(&current).ok() != serde_json::to_value(&result.host).ok() {
                return Err("Inventory changed since preview. Preview again.".into());
            }
            let plan = result.plan.as_ref().ok_or("Missing reboot review.")?;
            if now < plan.created_at || now - plan.created_at > 900 {
                return Err("Preview expired. Preview again.".into());
            }
        }
        if let Some(window) = &window {
            window.require_open()?;
        }
        run.window = window;
        run.minimum_healthy = minimum_healthy;
        run.approved_at.get_or_insert(now);
        run.phase = "apply".into();
        run.active = true;
        run.stop_requested = false;
        save(&store.directory, &run)?;
        let accepted = run.clone();
        session.run = Some(run);
        self.spawn(&mut session, store.directory.clone(), env.clone(), "apply")?;
        Ok(accepted)
    }
    pub fn refresh(&self, store: &Store, env: &Environment, id: &str) -> Result<Run> {
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        initialize(&mut session, &store.directory)?;
        let mut run = session.run.clone().ok_or("No reboot run exists.")?;
        if run.id != id || run.active {
            return Err("Run changed or is already being monitored.".into());
        }
        run.active = true;
        save(&store.directory, &run)?;
        let accepted = run.clone();
        session.run = Some(run);
        session.recovery_pending = false;
        self.spawn(&mut session, store.directory.clone(), env.clone(), "status")?;
        Ok(accepted)
    }
    pub fn stop(&self, store: &Store, id: &str) -> Result<()> {
        let mut session = self.session.lock().map_err(|_| "Reboots unavailable.")?;
        initialize(&mut session, &store.directory)?;
        let run = session.run.as_mut().ok_or("No reboot run exists.")?;
        if run.id != id {
            return Err("Run changed.".into());
        }
        run.stop_requested = true;
        save(&store.directory, run)
    }
    pub fn shutdown(&self) {
        if let Ok(mut session) = self.session.lock() {
            session.closing = true;
        }
    }
    fn spawn(
        &self,
        session: &mut Session,
        directory: PathBuf,
        env: Environment,
        mode: &'static str,
    ) -> Result<()> {
        let shared = self.session.clone();
        let error_directory = directory.clone();
        if thread::Builder::new()
            .name("ubuntu-reboots".into())
            .spawn(move || {
                let execution = execute(&shared, &directory, &env, mode, |host, env, action, id, boot_id| {
                    if action == "health" {
                        let health = remote(&shared, host, env, action, id, boot_id)?;
                        if let Some(check) = &host.settings.maintenance_check {
                            check.run(host, env)?;
                        }
                        return Ok(health);
                    }
                    if action == "apply" {
                        let store = Store { directory: directory.clone() };
                        if store.get(&host.id)?.settings.maintenance_exclusion.is_some() {
                            return Ok(json!({"state": "failed", "message": "Host excluded before dispatch. No change submitted."}));
                        }
                    }
                    crate::maintenance_health::verify(host, env, action, || remote(&shared, host, env, action, id, boot_id))
                });
                let mut session = shared.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(run) = &mut session.run {
                    if let Err(error) = execution {
                        for result in &mut run.results {
                            if matches!(
                                result.state.as_str(),
                                "waiting" | "ready" | "launching" | "running"
                            ) {
                                result.state =
                                    if matches!(result.state.as_str(), "launching" | "running") {
                                        "unknown"
                                    } else {
                                        "failed"
                                    }
                                    .into();
                                result.message = error.clone();
                            }
                        }
                    }
                    run.active = false;
                    if mode == "apply" {
                        for result in &mut run.results {
                            if result.state == "ready" {
                                result.state = "skipped".into();
                                result.message = "Not started; rollout stopped.".into();
                            }
                        }
                    }
                    run.phase =
                        if mode == "preview" && run.results.iter().all(|r| r.state == "ready") {
                            "review"
                        } else {
                            "finished"
                        }
                        .into();
                    if let Err(error) = save(&directory, run) {
                        // The last durable record remains unresolved on restart.
                        log::error!("Could not persist reboot results: {error}");
                        session.persistence_error = Some(format!("Reboot journal could not be saved: {error}. Restart to recover before another reboot."));
                    }
                }
            })
            .is_err()
        {
            if let Some(run) = &mut session.run {
                run.recover();
                save(&error_directory, run).ok();
            }
            return Err(
                "Cannot start reboot worker. Reopen Admin-Tower to recover its journal.".into(),
            );
        }
        Ok(())
    }
}

fn execute<F>(
    shared: &Arc<Mutex<Session>>,
    directory: &Path,
    env: &Environment,
    mode: &str,
    mut remote: F,
) -> Result<()>
where
    F: FnMut(&Host, &Environment, &str, &str, &str) -> Result<Value>,
{
    let snapshot = shared
        .lock()
        .map_err(|_| "Run unavailable.")?
        .run
        .clone()
        .ok_or("No run.")?;
    let mut halt = false;
    for (index, original) in snapshot.results.iter().enumerate() {
        if mode == "status"
            && !matches!(original.state.as_str(), "unknown" | "running" | "launching")
        {
            continue;
        }
        let mut health_error = None;
        if mode == "apply" && !halt {
            if let Some(minimum) = snapshot.minimum_healthy {
                let session = shared.lock().map_err(|_| "Run unavailable.")?;
                let run = session.run.as_ref().ok_or("No run.")?;
                if session.closing || run.stop_requested {
                    break;
                }
                drop(session);
                let healthy = snapshot
                    .results
                    .iter()
                    .enumerate()
                    .filter(|(peer, _)| *peer != index)
                    .filter(|(_, peer)| {
                        remote(&peer.host, env, "health", &snapshot.id, "")
                            .is_ok_and(|value| value["state"] == "healthy")
                    })
                    .take(minimum)
                    .count();
                if healthy < minimum {
                    health_error = Some(format!(
                        "Required {minimum} healthy peer hosts before reboot. Verified {healthy}."
                    ));
                }
            }
        }
        {
            let mut session = shared.lock().map_err(|_| "Run unavailable.")?;
            if session.closing {
                break;
            }
            let run = session.run.as_mut().ok_or("No run.")?;
            if mode != "status" && (halt || run.stop_requested) {
                run.results[index].state = "skipped".into();
                run.results[index].message = "Not started; rollout stopped.".into();
                save(directory, run)?;
                continue;
            }
            if let Some(error) = health_error {
                run.results[index].state = "skipped".into();
                run.results[index].message = error;
                save(directory, run)?;
                halt = true;
                continue;
            }
            if let Some(window) = &snapshot.window {
                if let Err(error) = window.check_dispatch(mode == "apply") {
                    run.results[index].state = "skipped".into();
                    run.results[index].message = error;
                    save(directory, run)?;
                    halt = true;
                    continue;
                }
            }
            if mode == "apply" {
                run.results[index].state = "launching".into();
                crate::maintenance_history::record(&mut run.results[index].transitions, "launching");
                save(directory, run)?;
            }
        }
        let result = remote(&original.host, env, mode, &snapshot.id, &original.boot_id);
        let mut session = shared.lock().map_err(|_| "Run unavailable.")?;
        let run = session.run.as_mut().ok_or("No run.")?;
        update_result(&mut run.results[index], &result, mode)?;
        halt = !matches!(run.results[index].state.as_str(), "successful" | "ready");
        save(directory, run)?;
    }
    Ok(())
}
fn update_result(host: &mut HostResult, result: &Result<Value>, mode: &str) -> Result<()> {
    host.observed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs());
    match result {
        Err(error) => {
            if mode != "preview" && crate::maintenance_health::outcome(error) == "timed-out" {
                host.recovery_timed_out = true;
            }
            host.state = if mode == "preview" {
                "failed"
            } else {
                "unknown"
            }
            .into();
            host.message = error.clone();
        }
        Ok(value) => {
            let state = value["state"]
                .as_str()
                .ok_or("Missing remote result state.")?;
            if !matches!(
                state,
                "ready" | "running" | "successful" | "failed" | "unknown"
            ) || (mode != "preview" && state == "ready")
            {
                return Err("Unexpected remote result state.".into());
            }
            if let Some(baseline) = value["healthOutcomes"]["baseline"].as_str() {
                host.health_outcomes.baseline = Some(baseline.into());
            }
            if let Some(postflight) = value["healthOutcomes"]["postflight"].as_str() {
                host.health_outcomes.postflight = Some(postflight.into());
                host.recovery_timed_out |= postflight == "timed-out";
            }
            host.message = value["message"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(8000)
                .collect();
            host.reboot_required = value["rebootRequired"]
                .as_bool()
                .unwrap_or(host.reboot_required);
            if state == "ready" {
                host.plan = Some(
                    serde_json::from_value(value["plan"].clone())
                        .map_err(|_| "Invalid reboot review.")?,
                );
                let boot_id = &host.plan.as_ref().unwrap().boot_id;
                inventory::validate_id(boot_id)?;
                host.boot_id = boot_id.clone();
            } else if let Some(plan) = value.get("plan") {
                host.observed_boot = Some(
                    serde_json::from_value(plan.clone())
                        .map_err(|_| "Invalid post-reboot observation.")?,
                );
            }
            host.state = state.into();
        }
    }
    crate::maintenance_history::record(&mut host.transitions, &host.state);
    Ok(())
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn remote(
    shared: &Arc<Mutex<Session>>,
    host: &Host,
    env: &Environment,
    action: &str,
    id: &str,
    boot_id: &str,
) -> Result<Value> {
    inventory::validate_id(id)?;
    if !matches!(action, "preview" | "apply" | "status" | "health") {
        return Err("Invalid reboot action.".into());
    }
    if !matches!(action, "preview" | "health") {
        inventory::validate_id(boot_id)?;
    }
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let mut variables = automation::host_variables(host, &prepared);
    if action == "apply" {
        if let Err(error) = crate::ansible::check_maintenance_transport(root.path(), &variables) {
            return Ok(
                json!({ "state": "failed", "message": format!("SSH preflight failed. No reboot was submitted. {error}") }),
            );
        }
    }
    variables["ansible_become"] = json!(true);
    variables["ansible_become_method"] = json!("sudo");
    variables["ansible_become_user"] = json!("root");
    variables["ansible_become_flags"] = json!("-H -S -n");
    let original = shared
        .lock()
        .map_err(|_| "Reboot unavailable.")?
        .run
        .as_ref()
        .and_then(|r| r.results.iter().find(|r| r.host.id == host.id))
        .cloned()
        .ok_or("Reboot host unavailable.")?;
    let token = original.plan.as_ref().and_then(|plan| plan.identity_token.as_deref())
        .filter(|value| value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()));
    if matches!(action, "apply" | "status") && token.is_none() {
        return Ok(json!({
            "state": if action == "apply" { "failed" } else { "unknown" },
            "message": "Recovery review required. No reviewed identity is available. Verify the original host and review again."
        }));
    }
    let token = token.unwrap_or_default();
    let prefix = format!("{}\n--- {} ---\n", original.logs, action);
    let mut logs = |output: String| {
        let text = format!("{prefix}{output}");
        let bytes = text.as_bytes();
        let tail =
            String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(65536)..]).into_owned();
        if let Ok(mut session) = shared.lock() {
            if let Some(run) = &mut session.run {
                if run.id == id {
                    if let Some(result) = run.results.iter_mut().find(|r| r.host.id == host.id) {
                        result.logs = tail;
                    }
                }
            }
        }
    };
    if action == "apply" {
        let plan = original.plan.as_ref().ok_or("Review reboot first.")?;
        let args = reboot_arguments(id, boot_id, plan.created_at, token)?;
        // Failure after dispatch is ambiguous. Recovery only observes; it never calls this module.
        let value = invoke(
            root.path(),
            variables.clone(),
            "ansible.builtin.reboot",
            args,
            Duration::from_secs(1230),
            &mut logs,
        )?;
        if value["rebooted"] != true {
            return Err("Ansible did not verify a reboot. Refresh status.".into());
        }
        return remote(shared, host, env, "status", id, boot_id);
    }
    let script = root.path().join("ubuntu_reboot.py");
    fs::write(&script, HELPER).map_err(|e| e.to_string())?;
    let probe = action;
    let args = json!({"cmd": format!("{} {probe} {id} {boot_id} 0 {token}", script.display()), "executable": "/usr/bin/python3"});
    let value = invoke(
        root.path(),
        variables,
        "ansible.builtin.script",
        args,
        Duration::from_secs(90),
        &mut logs,
    )?;
    let mut result = value["stdout"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .ok_or("Invalid reboot response.")?;
    if result["state"] == "successful" {
        let new: Plan = serde_json::from_value(result["plan"].clone())
            .map_err(|_| "Invalid reboot verification.")?;
        if new.boot_id == boot_id {
            return Err("A new boot has not been verified.".into());
        }
        let before = original
            .plan
            .as_ref()
            .ok_or("Missing original reboot review.")?;
        let failures: Vec<_> = new
            .failed_services
            .iter()
            .filter(|name| !before.failed_services.contains(name))
            .collect();
        if !failures.is_empty() {
            result["state"] = json!("failed");
            result["message"] = json!(format!("New boot verified, but additional services failed: {}. Remaining hosts were stopped.", failures.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let expected = shared
            .lock()
            .map_err(|_| "Reboot unavailable.")?
            .run
            .as_ref()
            .and_then(|run| run.expected_kernel.clone());
        if let Some(expected) = expected {
            if new.kernel.as_deref() != Some(expected.as_str()) {
                result["state"] = json!("failed");
                result["message"] = json!(format!("A new boot was verified, but the expected kernel {expected} is not running. Review boot and service status."));
            }
        }
    }
    Ok(result)
}

fn reboot_arguments(id: &str, boot_id: &str, created_at: u64, token: &str) -> Result<Value> {
    inventory::validate_id(id)?;
    inventory::validate_id(boot_id)?;
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid reboot identity token.".into());
    }
    Ok(json!({
        "reboot_command": format!("/usr/bin/python3 -c {} reboot {id} {boot_id} {created_at} {token}", quote(HELPER)),
        "boot_time_command": "/usr/bin/cat /proc/sys/kernel/random/boot_id",
        "test_command": r#"/bin/sh -c 's=$(/usr/bin/systemctl is-system-running); [ "$s" = running ] || [ "$s" = degraded ]'"#,
        "connect_timeout": 5,
        "reboot_timeout": 600
    }))
}

#[cfg(test)]
pub(crate) fn exercise_reboot_transport(
    host: &Host,
    env: &Environment,
    output: &mut dyn FnMut(String),
) -> Result<Value> {
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let variables = automation::host_variables(host, &prepared);
    let args = reboot_arguments(
        &uuid::Uuid::new_v4().to_string(),
        "11111111-1111-4111-8111-111111111111",
        1,
        &"a".repeat(64),
    )?;
    invoke(
        root.path(),
        variables,
        "ansible.builtin.reboot",
        args,
        Duration::from_secs(60),
        output,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_directory() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap()
    }
    #[test]
    fn legacy_journal_import_is_retryable_and_preserves_original_bytes() {
        let directory = test_directory();
        let root = directory.path();
        let mut legacy = serde_json::to_value(fixture()).unwrap();
        legacy.as_object_mut().unwrap().remove("recordVersion");
        legacy["results"][0]["state"] = "launching".into();
        let original = serde_json::to_vec_pretty(&legacy).unwrap();
        let mut file = tempfile::NamedTempFile::new_in(root).unwrap();
        file.write_all(&original).unwrap();
        file.persist(root.join(JOURNAL)).unwrap();
        let records = root.join("maintenance-runs");
        fs::write(&records, "blocked").unwrap();
        assert!(initialize(&mut Session::default(), root).is_err());
        assert_eq!(fs::read(root.join(JOURNAL)).unwrap(), original);
        fs::remove_file(&records).unwrap();
        for _ in 0..2 {
            let mut session = Session::default();
            // Parallel tests can briefly inherit the previous lock across fork/exec.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while let Err(error) = initialize(&mut session, root) {
                assert!(
                    error.contains("another Admin-Tower instance")
                        && std::time::Instant::now() < deadline,
                    "{error}"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let recovered = session.run.unwrap();
            assert_eq!(recovered.record_version, 1);
            assert_eq!(recovered.results[0].state, "unknown");
            assert_eq!(recovered.id, legacy["id"].as_str().unwrap());
        }
        let mut copies = fs::read_dir(records.join("imported-v1")).unwrap();
        assert_eq!(fs::read(copies.next().unwrap().unwrap().path()).unwrap(), original);
        assert!(copies.next().is_none());
    }

    #[test]
    fn approval_and_host_snapshot_survive_restart() {
        let directory = test_directory();
        let mut run = fixture();
        run.active = false;
        run.phase = "finished".into();
        run.approved_at = Some(12345);
        run.results[0].state = "successful".into();
        save(directory.path(), &run).unwrap();
        let mut session = Session::default();
        initialize(&mut session, directory.path()).unwrap();
        let restored = session.run.unwrap();
        assert_eq!(restored.id, run.id);
        assert_eq!(restored.approved_at, Some(12345));
        assert_eq!(restored.results[0].state, "successful");
        assert_eq!(
            serde_json::to_value(&restored.results[0].host).unwrap(),
            serde_json::to_value(&run.results[0].host).unwrap()
        );
    }

    fn fixture() -> Run {
        Run {
            excluded: Vec::new(),
            read_only: false,
            record_version: 1,
            approved_at: None,
            expected_kernel: None,
            minimum_healthy: None,
            window: None,
            id: uuid::Uuid::new_v4().to_string(),
            target_label: "Servers".into(),
            phase: "apply".into(),
            active: true,
            stop_requested: false,
            results: (1..=2)
                .map(|i| HostResult {
                    recovery_timed_out: false,
                    transitions: Vec::new(),
                    health_outcomes: Default::default(),
                    observed_at: None,
                    host: Host {
                        id: uuid::Uuid::new_v4().to_string(),
                        settings: inventory::HostInput {
                            name: format!("Host {i}"),
                            address: format!("192.0.2.{i}"),
                            username: "root".into(),
                            port: 22,
                            tags: Vec::new(),
                            maintenance_note: None,
                            maintenance_exclusion: None,
                            console_url: None,
                            jump_host: None,
                            maintenance_check: None,
                            authentication: inventory::Authentication::KeyFile {
                                filename: "id_ed25519".into(),
                            },
                        },
                    },
                    state: "ready".into(),
                    message: String::new(),
                    boot_id: "11111111-1111-4111-8111-111111111111".into(),
                    reboot_required: false,
                    logs: String::new(),
                    observed_boot: None,
                    plan: Some(Plan {
                        identity_token: None,
                        application_baseline: None,
                        kernel: None,
                        uptime_seconds: None,
                        boot_id: "11111111-1111-4111-8111-111111111111".into(),
                        requested_by: vec![],
                        ssh_startup: String::new(),
                        os: "Ubuntu".into(),
                        created_at: 0,
                        failed_services: vec![],
                    }),
                })
                .collect(),
        }
    }
    #[test]
    fn rolling_reboot_checks_peers_again_after_each_dispatch() {
        let directory = test_directory();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut run = fixture();
        run.minimum_healthy = Some(1);
        let shared = Arc::new(Mutex::new(Session {
            run: Some(run),
            ..Session::default()
        }));
        let mut calls = Vec::new();
        execute(
            &shared,
            directory.path(),
            &env,
            "apply",
            |host, _, mode, _, _| {
                calls.push((host.settings.address.clone(), mode.to_owned()));
                let state = match (mode, calls.len()) {
                    ("health", 1) => "healthy",
                    ("apply", 2) => "successful",
                    ("health", 3) => "unhealthy",
                    _ => panic!("Unexpected dispatch"),
                };
                Ok(json!({ "state": state }))
            },
        )
        .unwrap();
        let session = shared.lock().unwrap();
        let results = &session.run.as_ref().unwrap().results;
        assert_eq!(calls[0].0, results[1].host.settings.address);
        assert_eq!(calls[2].0, results[0].host.settings.address);
        assert_eq!(results[0].state, "successful");
        assert_eq!(results[1].state, "skipped");
        assert!(results[1].message.contains("Verified 0"));
    }

    #[test]
    fn interrupted_launch_is_unknown_and_queued_hosts_never_resume() {
        let mut run = fixture();
        run.results[0].state = "launching".into();
        run.recover();
        assert!(!run.active);
        assert!(run.unresolved());
        assert_eq!(run.results[0].state, "unknown");
        assert_eq!(run.results[1].state, "skipped");
    }
    #[test]
    fn review_cannot_overwrite_an_unconfirmed_reboot() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let mut run = fixture();
        run.results[0].state = "running".into();
        save(directory.path(), &run).unwrap();
        let reboots = Reboots::default();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        assert!(reboots
            .preview(&store, &env, String::new(), Vec::new(),)
            .unwrap_err()
            .contains("unconfirmed"));
        let recovered = reboots.latest(&store).unwrap().unwrap();
        assert_eq!(recovered.id, run.id);
        assert!(recovered.unresolved());
    }
    #[test]
    fn separate_instances_cannot_dispatch_concurrent_reboots() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let first = Reboots::default();
        let second = Reboots::default();
        assert!(first.latest(&store).unwrap().is_none());
        assert!(second.latest(&store).unwrap_err().contains("another"));
        let env = Environment { home: directory.path().into(), agent_socket: None };
        let mut run = fixture();
        run.results[0].state = "launching".into();
        save(directory.path(), &run).unwrap();
        let before = fs::read(directory.path().join(JOURNAL)).unwrap();
        let observed = second.latest_with_recovery(&store, &env).unwrap().unwrap();
        assert_eq!(observed.id, run.id);
        assert!(observed.read_only && observed.active);
        assert_eq!(observed.results[0].state, "launching");
        assert!(second.stop(&store, &run.id).unwrap_err().contains("another"));
        assert!(second.refresh(&store, &env, &run.id).unwrap_err().contains("another"));
        assert_eq!(fs::read(directory.path().join(JOURNAL)).unwrap(), before);
        run.results[0].state = "successful".into();
        save(directory.path(), &run).unwrap();
        assert_eq!(second.inspect(&store).unwrap().unwrap().results[0].state, "successful");
        assert!(second.session.lock().unwrap().lock.is_none());
    }
    #[test]
    fn corrupt_journal_is_preserved_and_blocks_execution() {
        let directory = test_directory();
        let file = directory.path().join(JOURNAL);
        fs::write(&file, "broken").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Reboots::default()
            .latest(&Store {
                directory: directory.path().to_owned()
            })
            .unwrap_err()
            .contains("preserved"));
        assert_eq!(fs::read_to_string(file).unwrap(), "broken");
    }
    crate::run_records::shutdown_test!("reboots::tests::forced_shutdown_never_replays_dispatch");

    #[test]
    fn journal_write_failure_stops_before_remote_contact() {
        let directory = test_directory();
        fs::create_dir(directory.path().join(JOURNAL)).unwrap();
        let shared = Arc::new(Mutex::new(Session {
            run: Some(fixture()),
            ..Default::default()
        }));
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let error = execute(&shared, directory.path(), &env, "apply", |_, _, _, _, _| {
            panic!("must not dispatch without a durable journal")
        }).unwrap_err();
        assert!(error.contains("disk space"));
        assert!(error.contains("permissions"));
        assert!(error.contains("verify the host"));
    }

    #[test]
    fn dispatch_is_journaled_before_contact_and_failure_stops_remaining_hosts() {
        let directory = test_directory();
        let shared = Arc::new(Mutex::new(Session {
            run: Some(fixture()),
            ..Default::default()
        }));
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut calls = 0;
        execute(
            &shared,
            directory.path(),
            &env,
            "apply",
            |_, _, action, _, _| {
                calls += 1;
                assert_eq!(action, "apply");
                let durable: Run =
                    serde_json::from_slice(&fs::read(directory.path().join(JOURNAL)).unwrap())
                        .unwrap();
                assert_eq!(durable.results[0].state, "launching");
                Err("SSH connection lost".into())
            },
        )
        .unwrap();
        assert_eq!(calls, 1);
        let session = shared.lock().unwrap();
        let run = session.run.as_ref().unwrap();
        assert_eq!(run.results[0].state, "unknown");
        assert_eq!(run.results[1].state, "skipped");
    }
    #[test]
    fn stop_after_current_host_does_not_cancel_the_submitted_reboot() {
        let directory = test_directory();
        let shared = Arc::new(Mutex::new(Session {
            run: Some(fixture()),
            ..Default::default()
        }));
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut calls = 0;
        execute(&shared, directory.path(), &env, "apply", |_, _, _, _, _| {
            calls += 1;
            shared.lock().unwrap().run.as_mut().unwrap().stop_requested = true;
            Ok(json!({"state":"successful", "message":"done", "rebootRequired":true}))
        })
        .unwrap();
        assert_eq!(calls, 1);
        let session = shared.lock().unwrap();
        let run = session.run.as_ref().unwrap();
        assert_eq!(run.results[0].state, "successful");
        assert!(run.results[0].reboot_required);
        assert_eq!(run.results[1].state, "skipped");
    }
    #[test]
    fn reconciliation_only_observes_and_never_starts_a_ready_host() {
        let directory = test_directory();
        let mut run = fixture();
        run.results[0].state = "unknown".into();
        let shared = Arc::new(Mutex::new(Session {
            run: Some(run),
            ..Default::default()
        }));
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut calls = 0;
        execute(
            &shared,
            directory.path(),
            &env,
            "status",
            |_, _, action, _, _| {
                calls += 1;
                assert_eq!(action, "status");
                Ok(json!({"state":"successful"}))
            },
        )
        .unwrap();
        assert_eq!(calls, 1);
    }
    #[test]
    fn a_stale_or_missing_preview_never_starts_a_worker() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let reboots = Reboots::default();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        assert!(reboots.apply(&store, &env, "anything", None, None).is_err());
        let mut run = fixture();
        run.phase = "review".into();
        run.active = false;
        for result in &mut run.results {
            result.host = store.save(None, result.host.settings.clone()).unwrap();
        }
        let id = run.id.clone();
        reboots.session.lock().unwrap().run = Some(run);
        assert!(reboots
            .apply(&store, &env, &id, None, None)
            .unwrap_err()
            .contains("expired"));
        assert!(!reboots.latest(&store).unwrap().unwrap().active);
    }
    #[test]
    fn reboot_helper_regressions() {
        let status = std::process::Command::new("/usr/bin/python3")
            .args([
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "tests",
                "-p",
                "test_ubuntu_reboot.py",
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[test]
    fn reboot_timeout_survives_reconciliation_and_is_distinct_from_probe_failure() {
        let mut host = fixture().results.remove(0);
        update_result(&mut host, &Err("Ansible timed out".into()), "apply").unwrap();
        assert_eq!(host.state, "unknown");
        assert!(host.recovery_timed_out);
        assert!(host.health_outcomes.postflight.is_none());
        update_result(&mut host, &Ok(json!({
            "state": "failed", "healthOutcomes": {"postflight": "failed"}
        })), "status").unwrap();
        let recovered: HostResult = serde_json::from_value(json!(host)).unwrap();
        assert!(recovered.recovery_timed_out);
        assert_eq!(recovered.health_outcomes.postflight.as_deref(), Some("failed"));
    }

    #[test]
    fn completed_reboot_retains_before_and_after_observations() {
        let mut run = fixture();
        let host = &mut run.results[0];
        let original = host.plan.clone().unwrap();
        let mut after = original.clone();
        after.boot_id = uuid::Uuid::new_v4().to_string();
        after.kernel = Some("7.0.0-test".into());
        after.uptime_seconds = Some(6);
        after.failed_services = vec!["example.service".into()];
        update_result(
            host,
            &Ok(json!({"state": "successful", "plan": after})),
            "apply",
        )
        .unwrap();
        assert_eq!(host.plan.as_ref().unwrap().boot_id, original.boot_id);
        let observed = host.observed_boot.as_ref().unwrap();
        assert_eq!(observed.boot_id, after.boot_id);
        assert_eq!(observed.uptime_seconds, Some(6));
        assert_eq!(observed.failed_services, ["example.service"]);
    }
}
