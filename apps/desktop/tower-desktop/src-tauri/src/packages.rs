//! Durable, reviewed Ubuntu package updates. A remote systemd service owns APT.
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
    time::{Duration, Instant},
};

const JOURNAL: &str = "package-updates.json";
const LIMIT: u64 = 4 * 1024 * 1024;
const HELPER: &str = include_str!("ubuntu_packages.py");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyChange {
    name: String,
    action: String,
    protected: bool,
    from_version: String,
    to_version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub name: String,
    pub from_version: String,
    pub to_version: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_review: Option<Vec<DependencyChange>>,
    #[serde(default)]
    pub kernel: bool,
    #[serde(default, rename = "bootFreeMiB")]
    pub boot_free_mi_b: Option<u64>,
    #[serde(default, rename = "bootRequiredMiB")]
    pub boot_required_mi_b: Option<u64>,
    #[serde(default)]
    pub boot_target: Option<String>,
    #[serde(default)]
    pub kernel_flavor: Option<String>,
    #[serde(default)]
    pub running_kernel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_baseline: Option<String>,
    pub packages: Vec<Package>,
    pub os: String,
    pub created_at: u64,
    pub failed_services: Vec<String>,
    pub deferred: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub deferred_reasons: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub package_origins: std::collections::BTreeMap<String, String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChanges {
    added: Vec<String>,
    removed: Vec<String>,
    changed: Vec<Package>,
}

fn compare_reviews(previous: &[Package], current: &[Package]) -> ReviewChanges {
    let mut remaining: std::collections::BTreeMap<_, _> =
        previous.iter().map(|p| (p.name.as_str(), p)).collect();
    let mut delta = ReviewChanges::default();
    for package in current {
        match remaining.remove(package.name.as_str()) {
            None => delta.added.push(package.name.clone()),
            Some(old) if old.from_version != package.from_version || old.to_version != package.to_version => {
                delta.changed.push(old.clone());
            }
            _ => {}
        }
    }
    delta.removed.extend(remaining.into_keys().map(String::from));
    delta
}

fn previous_review(run: Option<&Run>, host: &Host, kernel: bool) -> Option<Vec<Package>> {
    let review = run.filter(|r| !r.dependencies && r.phase == "review" && r.kernel == kernel && !r.active)?;
    let result = review.results.iter().find(|r| r.host.id == host.id && r.state == "ready")?;
    if serde_json::to_value(&result.host).ok()? != serde_json::to_value(host).ok()? {
        return None;
    }
    Some(result.plan.as_ref()?.packages.clone())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostResult {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub installed_versions: std::collections::BTreeMap<String, Option<String>>,
    #[serde(skip)]
    previous_packages: Option<Vec<Package>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_changes: Option<ReviewChanges>,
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
    pub digest: String,
    pub reboot_required: bool,
    #[serde(default)]
    pub logs: String,
    #[serde(default)]
    pub log_error: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchPolicy {
    size: usize,
    failure_limit: usize,
    #[serde(default)]
    tag_limit: Option<usize>,
    #[serde(default)]
    group_limit: Option<usize>,
}

impl BatchPolicy {
    fn check_domains(self, hosts: &[Host], groups: &[inventory::Group]) -> Result<()> {
        if let Some(limit) = self.tag_limit {
            let mut counts = std::collections::HashMap::new();
            for host in hosts {
                for tag in host.settings.tags.iter().collect::<std::collections::HashSet<_>>() {
                    let count = counts.entry(tag).or_insert(0usize);
                    *count += 1;
                    if *count > limit {
                        return Err(format!("Batch exceeds the limit of {limit} concurrent hosts for tag {tag}."));
                    }
                }
            }
        }
        if let Some(limit) = self.group_limit {
            for group in groups {
                if hosts.iter().filter(|h| group.member_ids.contains(&h.id)).count() > limit {
                    return Err(format!("Batch exceeds the limit of {limit} concurrent hosts for group {}.", group.name));
                }
            }
        }
        Ok(())
    }

    fn validate(self) -> Result<()> {
        if [self.tag_limit, self.group_limit].into_iter().flatten().any(|limit| !(1..=self.size).contains(&limit)) {
            return Err("Choose domain limits between one and the batch size.".into());
        }
        if !(2..=4).contains(&self.size) || !(1..=self.size).contains(&self.failure_limit) {
            return Err(
                "Choose two to four hosts per batch and a failure limit within the batch size."
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    #[serde(default)]
    pub excluded: Vec<inventory::Exclusion>,
    #[serde(default)]
    pub dependencies: bool,
    #[serde(default, skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    #[serde(default)]
    record_version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<u64>,
    #[serde(default)]
    pub kernel: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) batch_policy: Option<BatchPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) canary_host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window: Option<crate::maintenance_window::Window>,
    pub id: String,
    pub target_label: String,
    pub phase: String,
    pub active: bool,
    pub stop_requested: bool,
    #[serde(default)]
    pub pause_requested: bool,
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
                    format!("{message} Refresh remote status before further updates.")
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
pub struct Packages {
    session: Arc<Mutex<Session>>,
}

fn save(directory: &Path, run: &Run) -> Result<()> {
    write_journal(directory, run).map_err(crate::run_records::persistence_error)
}

fn write_journal(directory: &Path, run: &Run) -> Result<()> {
    // Remote logs stay on the host; do not let output exhaust the durable state journal.
    let mut durable = run.clone();
    for result in &mut durable.results {
        result.message = crate::diagnostics::durable_message(&result.state, &result.message);
        result.logs.clear();
        result.log_error.clear();
    }
    let bytes = serde_json::to_vec(&durable).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Package results exceed the journal size limit.".into());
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
    let lock_path = directory.join("package-updates.lock");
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
        return Err("Package updates are managed by another Admin-Tower instance.".into());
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
            return Err("Package journal is too large; preserved for recovery.".into());
        }
        let mut run: Run = serde_json::from_slice(&bytes)
            .map_err(|_| "Cannot read package journal; preserved for recovery.")?;
        inventory::validate_id(&run.id)?;
        for result in &mut run.results {
            inventory::validate_host(&result.host.settings)?;
            // Older journals misclassified the helper's successful database check.
            if result.state == "successful" {
                result.message = crate::diagnostics::durable_message(&result.state, &result.message);
            }
        }
        match run.record_version {
            0 if read_only => {}
            0 => {
                crate::run_records::import_once(directory, if run.kernel { "kernel" } else { "packages" }, &run.id, &bytes)?;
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
impl Packages {
    pub fn latest_with_recovery(&self, store: &Store, env: &Environment) -> Result<Option<Run>> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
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
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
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
        self.preview_mode(store, env, target_label, hosts, false)
    }

    pub(crate) fn preview_mode(
        &self,
        store: &Store,
        env: &Environment,
        target_label: String,
        hosts: Vec<Host>,
        kernel: bool,
    ) -> Result<Run> {
        self.preview_options(store, env, target_label, hosts, kernel, false)
    }

    pub(crate) fn preview_options(
        &self,
        store: &Store,
        env: &Environment,
        target_label: String,
        hosts: Vec<Host>,
        kernel: bool,
        dependencies: bool,
    ) -> Result<Run> {
        if dependencies && kernel {
            return Err("Choose one preview mode.".into());
        }
        if kernel && hosts.len() != 1 {
            return Err("Select exactly one Ubuntu host for standalone kernel maintenance.".into());
        }
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
        initialize(&mut session, &store.directory)?;
        if session.closing
            || session
                .run
                .as_ref()
                .is_some_and(|r| r.active || r.unresolved())
        {
            return Err("An update is active or unconfirmed. Refresh its status first.".into());
        }
        let (hosts, excluded) = inventory::maintenance_targets(hosts)?;
        if let Some(previous) = &session.run {
            for result in &previous.results {
                crate::maintenance_history::archive_snapshot(
                    &store.directory,
                    &result.host.id,
                    "packages",
                    &previous.id,
                    &result.state,
                    Some(crate::maintenance_history::Snapshot::new(
                        &result.host,
                        previous.approved_at,
                        previous.kernel,
                    ).with_evidence(&result.transitions, &result.health_outcomes)),
                )?;
            }
        }
        let run = Run {
            excluded,
            dependencies,
            read_only: false,
            record_version: 1,
            approved_at: None,
            kernel,
            batch_policy: None,
            canary_host_id: None,
            window: None,
            id: uuid::Uuid::new_v4().to_string(),
            target_label,
            phase: "preview".into(),
            active: true,
            stop_requested: false,
            pause_requested: false,
            results: hosts
                .into_iter()
                .map(|host| HostResult {
                    installed_versions: Default::default(),
                    previous_packages: if dependencies { None } else { previous_review(session.run.as_ref(), &host, kernel) },
                    review_changes: None,
                    transitions: Vec::new(),
                    health_outcomes: Default::default(),
                    observed_at: None,
                    host,
                    state: "waiting".into(),
                    message: String::new(),
                    plan: None,
                    digest: String::new(),
                    reboot_required: false,
                    logs: String::new(),
                    log_error: String::new(),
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
        canary_host_id: Option<String>,
        batch_policy: Option<BatchPolicy>,
    ) -> Result<Run> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
        initialize(&mut session, &store.directory)?;
        if session.closing {
            return Err("Application is closing.".into());
        }
        let mut run = session.run.clone().ok_or("Preview packages first.")?;
        store.verify_exclusions(&run.excluded)?;
        if run.results.iter().any(|r| r.host.settings.maintenance_exclusion.is_some()) {
            return Err("Target excluded from maintenance. Preview again.".into());
        }
        if run.dependencies || run.results.iter().any(|r| r.plan.as_ref().is_some_and(|p| p.dependency_review.is_some())) {
            return Err("Dependency simulations cannot be installed.".into());
        }
        let paused = run.phase == "paused";
        let continuing = run.phase == "canary-review" || paused;
        if run.id != id
            || run.active
            || (!continuing && run.phase != "review")
            || run.results.iter().any(|r| {
                r.state != "ready"
                    && !(paused && matches!(r.state.as_str(), "successful" | "failed"))
                    && !(continuing
                        && run.canary_host_id.as_deref() == Some(r.host.id.as_str())
                        && r.state == "successful")
            })
        {
            return Err("A complete, successful preview is required.".into());
        }
        if continuing && canary_host_id.is_some() {
            return Err("Approve the remaining hosts without selecting another canary.".into());
        }
        if let Some(canary) = &canary_host_id {
            if run.results.len() < 2
                || !run.results.iter().any(|result| {
                    &result.host.id == canary
                        && result
                            .plan
                            .as_ref()
                            .is_some_and(|plan| !plan.packages.is_empty())
                })
            {
                return Err("Choose one canary from a review with at least two hosts.".into());
            }
        }
        let batch_policy = if paused {
            run.batch_policy
        } else {
            batch_policy
        };
        if let Some(policy) = batch_policy {
            policy.validate()?;
            let targets: Vec<_> = run
                .results
                .iter()
                .filter(|result| {
                    result.state == "ready"
                        && canary_host_id.as_deref() != Some(result.host.id.as_str())
                })
                .map(|result| result.host.clone())
                .collect();
            if policy.group_limit.is_some() || policy.tag_limit.is_some() {
                let groups = store.groups()?;
                for batch in targets.chunks(policy.size) {
                    policy.check_domains(batch, &groups)?;
                }
            }
            if targets.chunks(policy.size).any(|batch| {
                batch
                    .iter()
                    .enumerate()
                    .any(|(index, host)| host.shares_endpoint_with(&batch[..index]))
            }) {
                return Err("Hosts in the same batch must use distinct SSH endpoints.".into());
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        for result in &run.results {
            if result.state != "ready" {
                continue;
            }
            let current = store.get(&result.host.id)?;
            if serde_json::to_value(&current).ok() != serde_json::to_value(&result.host).ok() {
                return Err("Inventory changed since preview. Preview again.".into());
            }
            let plan = result.plan.as_ref().ok_or("Missing package preview.")?;
            if run.kernel && (!plan.kernel || plan.boot_required_mi_b.is_none() || plan.kernel_flavor.is_none() || plan.running_kernel.is_none() || plan.boot_target.is_none()) {
                return Err("Kernel track or boot entry unavailable. Preview again.".into());
            }
            if now < plan.created_at || now - plan.created_at > 900 {
                return Err("Preview expired. Preview again.".into());
            }
        }
        let window = if continuing {
            window.or_else(|| run.window.clone())
        } else {
            window
        };
        if let Some(window) = &window {
            window.require_open()?;
        }
        run.window = window;
        run.batch_policy = batch_policy;
        if !continuing {
            run.canary_host_id = canary_host_id;
        }
        run.approved_at.get_or_insert(now);
        run.phase = "apply".into();
        run.active = true;
        run.stop_requested = false;
        run.pause_requested = false;
        save(&store.directory, &run)?;
        let accepted = run.clone();
        session.run = Some(run);
        let mode = if !continuing && accepted.canary_host_id.is_some() {
            "canary"
        } else {
            "apply"
        };
        self.spawn(&mut session, store.directory.clone(), env.clone(), mode)?;
        Ok(accepted)
    }
    pub fn refresh(&self, store: &Store, env: &Environment, id: &str) -> Result<Run> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
        initialize(&mut session, &store.directory)?;
        let mut run = session.run.clone().ok_or("No package run exists.")?;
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
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
        initialize(&mut session, &store.directory)?;
        let run = session.run.as_mut().ok_or("No package run exists.")?;
        if run.id != id {
            return Err("Run changed.".into());
        }
        run.stop_requested = true;
        save(&store.directory, run)
    }
    pub fn pause(&self, store: &Store, id: &str) -> Result<()> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Package updates unavailable.")?;
        initialize(&mut session, &store.directory)?;
        let run = session.run.as_mut().ok_or("No package run exists.")?;
        if run.id != id
            || !run.active
            || run.phase != "apply"
            || run.stop_requested
            || run.canary_host_id.as_ref().is_some_and(|id| {
                !run.results
                    .iter()
                    .any(|result| &result.host.id == id && result.state == "successful")
            })
        {
            return Err("Only an active package rollout can be paused.".into());
        }
        run.pause_requested = true;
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
            .name("ubuntu-packages".into())
            .spawn(move || {
                let preview_action = shared.lock().ok().and_then(|session| session.run.as_ref().map(|run| {
                    if run.dependencies { "dependency-preview" } else if run.kernel { "kernel-preview" } else { "preview" }
                })).unwrap_or("preview");
                let remote = |host: &Host, env: &Environment, action: &str, id: &str, digest: &str| {
                    let remote_action = if action == "preview" { preview_action } else { action };
                    if action == "apply" {
                        let store = Store { directory: directory.clone() };
                        if store.get(&host.id)?.settings.maintenance_exclusion.is_some() {
                            return Ok(json!({"state": "failed", "message": "Host excluded before dispatch. No change submitted."}));
                        }
                    }
                    crate::maintenance_health::verify(host, env, action, || remote_logged(&shared, host, env, remote_action, id, digest))
                };
                let batch_policy = session_batch_policy(&shared, mode);
                let execution = match batch_policy {
                    Ok(Some(policy)) => execute_batches(&shared, &directory, &env, policy, remote),
                    Ok(None) => execute(&shared, &directory, &env, mode, remote),
                    Err(error) => Err(error),
                };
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
                    let canary_passed = mode == "canary" && !run.stop_requested && run.results.iter().any(|result|
                        run.canary_host_id.as_deref() == Some(result.host.id.as_str()) && result.state == "successful");
                    let paused = mode == "apply" && run.pause_requested && !run.stop_requested && !run.unresolved()
                        && run.results.iter().any(|result| result.state == "ready");
                    if (mode == "apply" && !paused) || (mode == "canary" && !canary_passed) {
                        for result in &mut run.results {
                            if result.state == "ready" {
                                result.state = "skipped".into();
                                result.message = "Not started; rollout stopped.".into();
                            }
                        }
                    }
                    run.phase =
                        if paused {
                            "paused"
                        } else if canary_passed {
                            "canary-review"
                        } else if mode == "preview" && run.results.iter().all(|r| r.state == "ready") {
                            "review"
                        } else {
                            "finished"
                        }
                        .into();
                    if let Err(error) = save(&directory, run) {
                        // The last durable record remains unresolved on restart.
                        log::error!("Could not persist package results: {error}");
                        session.persistence_error = Some(format!("Package journal could not be saved: {error}. Restart to recover before further updates."));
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
                "Cannot start package worker. Reopen Admin-Tower to recover its journal.".into(),
            );
        }
        Ok(())
    }
}

fn session_batch_policy(shared: &Mutex<Session>, mode: &str) -> Result<Option<BatchPolicy>> {
    let session = shared.lock().map_err(|_| "Run unavailable.")?;
    let run = session.run.as_ref().ok_or("No run.")?;
    Ok(run.batch_policy.filter(|_| mode == "apply"))
}

fn execute_batches(
    shared: &Arc<Mutex<Session>>,
    directory: &Path,
    env: &Environment,
    policy: BatchPolicy,
    remote: impl Fn(&Host, &Environment, &str, &str, &str) -> Result<Value> + Sync,
) -> Result<()> {
    policy.validate()?;
    let snapshot = shared
        .lock()
        .map_err(|_| "Run unavailable.")?
        .run
        .clone()
        .ok_or("No run.")?;
    let ready: Vec<_> = snapshot
        .results
        .iter()
        .enumerate()
        .filter_map(|(index, result)| (result.state == "ready").then_some(index))
        .collect();
    for batch in ready.chunks(policy.size) {
        if policy.group_limit.is_some() || policy.tag_limit.is_some() {
            let store = Store { directory: directory.to_owned() };
            let hosts = batch.iter().map(|&index| store.get(&snapshot.results[index].host.id)).collect::<Result<Vec<_>>>()?;
            policy.check_domains(&hosts, &store.groups()?)?;
        }
        {
            let mut session = shared.lock().map_err(|_| "Run unavailable.")?;
            if session.closing {
                break;
            }
            let run = session.run.as_mut().ok_or("No run.")?;
            if run.stop_requested || run.pause_requested {
                break;
            }
            if let Some(window) = &snapshot.window {
                if let Err(error) = window.require_open() {
                    for result in run
                        .results
                        .iter_mut()
                        .filter(|result| result.state == "ready")
                    {
                        result.state = "skipped".into();
                        result.message = error.clone();
                    }
                    save(directory, run)?;
                    break;
                }
            }
            for &index in batch {
                run.results[index].state = "launching".into();
                crate::maintenance_history::record(&mut run.results[index].transitions, "launching");
            }
            save(directory, run)?;
        }
        thread::scope(|scope| {
            let workers: Vec<_> = batch
                .iter()
                .map(|&index| {
                    let snapshot = &snapshot;
                    let remote = &remote;
                    scope.spawn(move || {
                        monitor_host(shared, directory, env, "apply", snapshot, index, remote)
                    })
                })
                .collect();
            let mut result = Ok(());
            for worker in workers {
                let outcome = worker
                    .join()
                    .unwrap_or_else(|_| Err("A package worker exited unexpectedly.".into()));
                result = result.and(outcome);
            }
            result
        })?;
        let mut session = shared.lock().map_err(|_| "Run unavailable.")?;
        let run = session.run.as_mut().ok_or("No run.")?;
        let failures = batch
            .iter()
            .filter(|&&index| run.results[index].state == "failed")
            .count();
        let unconfirmed = batch
            .iter()
            .any(|&index| !matches!(run.results[index].state.as_str(), "successful" | "failed"));
        if unconfirmed || failures >= policy.failure_limit {
            let reason = if unconfirmed {
                "Not started; an earlier batch has an unconfirmed outcome."
            } else {
                "Not started; an earlier batch reached its failure limit."
            };
            for result in run
                .results
                .iter_mut()
                .filter(|result| result.state == "ready")
            {
                result.state = "skipped".into();
                result.message = reason.into();
            }
            save(directory, run)?;
            break;
        }
    }
    Ok(())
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
    let remote_mode = if mode == "canary" { "apply" } else { mode };
    for (index, original) in snapshot.results.iter().enumerate() {
        if (mode == "canary"
            && snapshot.canary_host_id.as_deref() != Some(original.host.id.as_str()))
            || (mode == "apply" && original.state != "ready")
        {
            continue;
        }
        if mode == "status"
            && !matches!(original.state.as_str(), "unknown" | "running" | "launching")
        {
            continue;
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
            if mode == "apply" && run.pause_requested {
                break;
            }
            if let Some(window) = &snapshot.window {
                if let Err(error) = window.check_dispatch(remote_mode == "apply") {
                    run.results[index].state = "skipped".into();
                    run.results[index].message = error;
                    save(directory, run)?;
                    halt = true;
                    continue;
                }
            }
            if remote_mode == "apply" {
                run.results[index].state = "launching".into();
                crate::maintenance_history::record(&mut run.results[index].transitions, "launching");
                save(directory, run)?;
            }
        }
        monitor_host(
            shared,
            directory,
            env,
            remote_mode,
            &snapshot,
            index,
            &mut remote,
        )?;
        let session = shared.lock().map_err(|_| "Run unavailable.")?;
        let run = session.run.as_ref().ok_or("No run.")?;
        halt = !matches!(run.results[index].state.as_str(), "successful" | "ready");
    }
    Ok(())
}

fn monitor_host(
    shared: &Arc<Mutex<Session>>,
    directory: &Path,
    env: &Environment,
    mode: &str,
    snapshot: &Run,
    index: usize,
    mut remote: impl FnMut(&Host, &Environment, &str, &str, &str) -> Result<Value>,
) -> Result<()> {
    let original = &snapshot.results[index];
    let mut result = remote(&original.host, env, mode, &snapshot.id, &original.digest);
    let started = Instant::now();
    loop {
        let state = match &result {
            Ok(value) => value["state"].as_str().unwrap_or("unknown"),
            Err(_) => {
                if mode == "preview" {
                    "failed"
                } else {
                    "unknown"
                }
            }
        };
        let mut session = shared.lock().map_err(|_| "Run unavailable.")?;
        let closing = session.closing;
        let run = session.run.as_mut().ok_or("No run.")?;
        update_result(&mut run.results[index], &result, mode)?;
        save(directory, run)?;
        let keep_polling = state == "running"
            && matches!(mode, "apply" | "status")
            && !closing
            && started.elapsed() < Duration::from_secs(7200);
        if !keep_polling {
            return Ok(());
        }
        drop(session);
        thread::sleep(Duration::from_secs(3));
        result = remote(
            &original.host,
            env,
            "status",
            &snapshot.id,
            &original.digest,
        );
    }
}
fn update_result(host: &mut HostResult, result: &Result<Value>, mode: &str) -> Result<()> {
    host.observed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs());
    match result {
        Err(error) => {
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
            if matches!(state, "successful" | "failed") {
                if let (Some(plan), Some(versions)) = (&host.plan, value["installedVersions"].as_object()) {
                    for package in &plan.packages {
                        if let Some(version) = versions.get(&package.name) {
                            let installed = match version {
                                Value::Null => None,
                                Value::String(v) if v.len() <= 256 && !v.is_empty()
                                    && v.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-:~".contains(&b)) => Some(v.clone()),
                                _ => continue,
                            };
                            host.installed_versions.insert(package.name.clone(), installed);
                        }
                    }
                }
            }
            if state == "ready" {
                host.plan = Some(
                    serde_json::from_value(value["plan"].clone())
                        .map_err(|_| "Invalid package plan.")?,
                );
                let digest = value["digest"].as_str().ok_or("Missing preview digest.")?;
                if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return Err("Invalid preview digest.".into());
                }
                host.digest = digest.into();
                if let (Some(previous), Some(plan)) = (host.previous_packages.take(), &host.plan) {
                    host.review_changes = Some(compare_reviews(&previous, &plan.packages));
                }
            }
            host.state = state.into();
        }
    }
    crate::maintenance_history::record(&mut host.transitions, &host.state);
    Ok(())
}

// Log transport is independent of the update outcome. Losing it never cancels APT.
fn remote_logged(
    shared: &Arc<Mutex<Session>>,
    host: &Host,
    env: &Environment,
    action: &str,
    id: &str,
    digest: &str,
) -> Result<Value> {
    use std::sync::atomic::{AtomicBool, Ordering};
    inventory::validate_id(id)?;
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| loop {
            let final_read = done.load(Ordering::SeqCst);
            let logs = remote_log(host, env, id);
            if let Ok(mut session) = shared.lock() {
                if let Some(run) = &mut session.run {
                    if run.id == id {
                        if let Some(result) = run.results.iter_mut().find(|r| r.host.id == host.id)
                        {
                            match logs {
                                Ok(logs) => {
                                    result.logs = logs;
                                    result.log_error.clear();
                                }
                                Err(error) => result.log_error = error,
                            }
                        }
                    }
                }
            }
            if final_read {
                break;
            }
            for _ in 0..10 {
                if done.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        struct Finish<'a>(&'a AtomicBool);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let _finish = Finish(&done);
        remote(host, env, action, id, digest)
    })
}

pub(crate) fn remote_log(host: &Host, env: &Environment, id: &str) -> Result<String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    inventory::validate_id(id)?;
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let errors = tempfile::tempfile().map_err(|e| e.to_string())?;
    // UUID validation above keeps this fixed remote command free of shell input.
    let tail = format!(
        "/usr/bin/tail -c 65536 -- /var/lib/admin-tower/package-updates/{id}/operation.log"
    );
    let remote = if host.settings.username == "root" {
        tail
    } else {
        format!("/usr/bin/sudo -n -- {tail}")
    };
    let mut child = automation::Process(
        Command::new("/usr/bin/ssh")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .args(["-o", "BatchMode=yes"])
            .args(&prepared.arguments)
            .arg(remote)
            .stdin(Stdio::null())
            .stdout(output.try_clone().map_err(|e| e.to_string())?)
            .stderr(errors.try_clone().map_err(|e| e.to_string())?)
            .process_group(0)
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let started = Instant::now();
    loop {
        if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
            return if status.success() {
                automation::log_tail(&output)
            } else {
                Err(format!(
                    "Live logs unavailable: {}",
                    automation::log_tail(&errors)?
                        .chars()
                        .take(1000)
                        .collect::<String>()
                ))
            };
        }
        if started.elapsed() > Duration::from_secs(5) {
            return Err("Live log connection timed out; task monitoring continues.".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn remote(host: &Host, env: &Environment, action: &str, id: &str, digest: &str) -> Result<Value> {
    inventory::validate_id(id)?;
    if !matches!(action, "preview" | "kernel-preview" | "dependency-preview" | "apply" | "status")
        || (!digest.is_empty()
            && (digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit())))
    {
        return Err("Invalid package action.".into());
    }
    let root = automation::private_root()?;
    let prepared = ssh::prepare(host, env, root.path())?;
    let mut variables = automation::host_variables(host, &prepared);
    if action == "apply" {
        if let Err(error) = crate::ansible::check_maintenance_transport(root.path(), &variables) {
            return Ok(
                json!({ "state": "failed", "message": format!("SSH preflight failed. No package update was submitted. {error}") }),
            );
        }
    }
    variables["ansible_become"] = json!(true);
    variables["ansible_become_method"] = json!("sudo");
    variables["ansible_become_user"] = json!("root");
    variables["ansible_become_flags"] = json!("-H -S -n");
    invoke_script(root.path(), variables, action, id, digest)
}

fn invoke_script(
    root: &Path,
    variables: Value,
    action: &str,
    id: &str,
    digest: &str,
) -> Result<Value> {
    fs::write(
        root.join("inventory.json"),
        serde_json::to_vec(&json!({"all":{"hosts":{"target":variables}}})).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    let script = root.join("ubuntu_packages.py");
    fs::write(&script, HELPER).map_err(|e| e.to_string())?;
    let tree = root.join("results");
    inventory::private_dir(&tree)?;
    let output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let args = json!({"cmd": format!("{} {action} {id} {digest}", script.display()), "executable":"/usr/bin/python3"});
    let mut command = automation::context(root)?;
    let mut child = automation::Process(
        command
            .args([
                "target",
                "-i",
                "inventory.json",
                "-m",
                "ansible.builtin.script",
                "-a",
                &args.to_string(),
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
    loop {
        if child.0.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        let timeout = if matches!(action, "preview" | "kernel-preview" | "dependency-preview") { 300 } else { 60 };
        if started.elapsed() > Duration::from_secs(timeout) {
            return Err("Ansible response timed out. An already launched server update may still be running.".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let path = tree.join("target");
    let mut bytes = Vec::new();
    if let Ok(file) = File::open(path) {
        file.take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
    }
    if bytes.len() > 1024 * 1024 {
        return Err("Oversized Ansible result.".into());
    }
    if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
        if let Some(stdout) = value["stdout"].as_str() {
            for line in stdout.lines().rev() {
                if let Ok(result) = serde_json::from_str::<Value>(line) {
                    if let Some(state) = result["state"].as_str() {
                        if matches!(state, "failed" | "unknown")
                            || (value["rc"].as_i64() == Some(0)
                                && value["failed"].as_bool() != Some(true)
                                && value["unreachable"].as_bool() != Some(true))
                        {
                            return Ok(result);
                        }
                    }
                }
            }
        }
        if let Some(message) = value["msg"].as_str() {
            return Err(crate::ansible::operator_diagnostic(message));
        }
    }
    Err(crate::ansible::operator_diagnostic(&automation::read_output(output)?))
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

    #[test]
    fn compares_only_matching_ready_reviews_and_keeps_delta_across_reload() {
        let mut run = fixture();
        run.active = false;
        run.phase = "review".into();
        let package = |name: &str, version: &str| Package {
            name: name.into(), from_version: "1".into(), to_version: version.into(),
        };
        run.results[0].plan.as_mut().unwrap().packages =
            vec![package("old", "2"), package("curl", "2"), package("same", "2")];
        let mut result = run.results[0].clone();
        assert!(previous_review(Some(&run), &result.host, true).is_none());
        result.host.settings.port = 2222;
        assert!(previous_review(Some(&run), &result.host, false).is_none());
        result.host.settings.port = 22;
        result.previous_packages = previous_review(Some(&run), &result.host, false);
        let mut plan = result.plan.take().unwrap();
        plan.packages = vec![package("new", "2"), package("curl", "3"), package("same", "2")];
        update_result(&mut result, &Ok(json!({
            "state": "ready", "plan": plan, "digest": "a".repeat(64)
        })), "preview").unwrap();
        let saved: HostResult = serde_json::from_value(json!(result)).unwrap();
        let delta = saved.review_changes.unwrap();
        assert_eq!(delta.added, ["new"]);
        assert_eq!(delta.removed, ["old"]);
        assert_eq!(delta.changed.len(), 1);
        assert_eq!(delta.changed[0].to_version, "2");
        assert!(saved.previous_packages.is_none());
    }

    fn fixture() -> Run {
        Run {
            excluded: Vec::new(),
            dependencies: false,
            read_only: false,
            record_version: 1,
            approved_at: None,
            kernel: false,
            batch_policy: None,
            canary_host_id: None,
            window: None,
            id: uuid::Uuid::new_v4().to_string(),
            target_label: "Servers".into(),
            phase: "apply".into(),
            active: true,
            stop_requested: false,
            pause_requested: false,
            results: (1..=2)
                .map(|i| HostResult {
                    installed_versions: Default::default(),
                    previous_packages: None,
                    review_changes: None,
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
                    digest: "a".repeat(64),
                    reboot_required: false,
                    logs: String::new(),
                    log_error: String::new(),
                    plan: Some(Plan {
                        dependency_review: None,
                        kernel: false,
                        boot_free_mi_b: None,
                        boot_required_mi_b: None,
                        boot_target: None,
                        kernel_flavor: None,
                        running_kernel: None,
                        application_baseline: None,
                        packages: vec![],
                        os: "Ubuntu".into(),
                        created_at: 0,
                        failed_services: vec![],
                        deferred: vec![],
                        deferred_reasons: Default::default(),
                        package_origins: Default::default(),
                    }),
                })
                .collect(),
        }
    }
    #[test]
    fn pause_keeps_unstarted_hosts_ready_and_resume_skips_completed_hosts() {
        let directory = test_directory();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let run = fixture();
        let shared = Arc::new(Mutex::new(Session {
            run: Some(run),
            ..Session::default()
        }));
        let mut dispatched = Vec::new();
        execute(
            &shared,
            directory.path(),
            &env,
            "apply",
            |host, _, _, _, _| {
                dispatched.push(host.settings.name.clone());
                shared.lock().unwrap().run.as_mut().unwrap().pause_requested = true;
                Ok(serde_json::json!({"state": "successful"}))
            },
        )
        .unwrap();
        {
            let mut session = shared.lock().unwrap();
            let run = session.run.as_mut().unwrap();
            assert_eq!(run.results[0].state, "successful");
            assert_eq!(run.results[1].state, "ready");
            assert_eq!(dispatched, ["Host 1"]);
            run.pause_requested = false;
        }
        execute(
            &shared,
            directory.path(),
            &env,
            "apply",
            |host, _, _, _, _| {
                dispatched.push(host.settings.name.clone());
                Ok(serde_json::json!({"state": "successful"}))
            },
        )
        .unwrap();
        assert_eq!(dispatched, ["Host 1", "Host 2"]);
    }

    #[test]
    fn domain_limits_count_overlapping_tags_and_groups() {
        let mut hosts: Vec<_> = fixture().results.into_iter().map(|r| r.host).collect();
        hosts[0].settings.tags = vec!["a".into(), "shared".into()];
        hosts[1].settings.tags = vec!["b".into(), "shared".into()];
        let groups = vec![inventory::Group {
            id: "group".into(), name: "Database".into(), matching_tag: None,
            member_ids: hosts.iter().map(|h| h.id.clone()).collect(),
        }];
        let mut policy = BatchPolicy { size: 2, failure_limit: 1, tag_limit: Some(1), group_limit: Some(1) };
        assert!(policy.check_domains(&hosts, &groups).unwrap_err().contains("shared"));
        policy.tag_limit = Some(2);
        assert!(policy.check_domains(&hosts, &groups).unwrap_err().contains("Database"));
        assert!(policy.check_domains(&hosts[..1], &groups).is_ok());
        policy.group_limit = Some(0);
        assert!(policy.validate().is_err());
    }

    #[test]
    fn rolling_batches_wait_for_all_active_hosts_and_honor_failure_limit() {
        let directory = test_directory();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        for (limit, expected) in [(1, "skipped"), (2, "successful")] {
            let mut run = fixture();
            let mut third = run.results[0].clone();
            third.host.id = uuid::Uuid::new_v4().to_string();
            third.host.settings.name = "Host 3".into();
            third.host.settings.address = "192.0.2.3".into();
            run.results.push(third);
            let shared = Arc::new(Mutex::new(Session {
                run: Some(run),
                ..Session::default()
            }));
            let first_batch_started = std::sync::atomic::AtomicUsize::new(0);
            let first_batch_finished = std::sync::atomic::AtomicUsize::new(0);
            use std::sync::atomic::Ordering::SeqCst;
            execute_batches(&shared, directory.path(), &env, BatchPolicy { size: 2, failure_limit: limit, tag_limit: None, group_limit: None }, |host, _, mode, _, _| {
                assert_eq!(mode, "apply");
                if host.settings.name == "Host 3" {
                    assert_eq!(first_batch_finished.load(SeqCst), 2);
                } else {
                    first_batch_started.fetch_add(1, SeqCst);
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while first_batch_started.load(SeqCst) < 2 {
                        assert!(Instant::now() < deadline, "Expected two concurrent workers");
                        thread::sleep(Duration::from_millis(5));
                    }
                    first_batch_finished.fetch_add(1, SeqCst);
                }
                Ok(serde_json::json!({"state": if host.settings.name == "Host 1" { "failed" } else { "successful" }}))
            }).unwrap();
            let session = shared.lock().unwrap();
            assert_eq!(session.run.as_ref().unwrap().results[2].state, expected);
        }
    }

    #[test]
    fn restarted_rollout_observes_original_job_without_replaying_updates() {
        let directory = test_directory();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut original = fixture();
        let mut queued = original.results[0].clone();
        queued.host.id = uuid::Uuid::new_v4().to_string();
        queued.host.settings.address = "192.0.2.3".into();
        original.results.push(queued);
        original.results[0].state = "successful".into();
        original.results[1].state = "running".into();
        save(directory.path(), &original).unwrap();
        let mut reopened = Session::default();
        initialize(&mut reopened, directory.path()).unwrap();
        assert!(reopened.recovery_pending);
        let shared = Arc::new(Mutex::new(reopened));
        let mut observations = 0;
        execute(
            &shared,
            directory.path(),
            &env,
            "status",
            |host, _, mode, id, digest| {
                observations += 1;
                assert_eq!(host.id, original.results[1].host.id);
                assert_eq!(mode, "status");
                assert_eq!(id, original.id);
                assert_eq!(digest, original.results[1].digest);
                Ok(serde_json::json!({"state": "successful"}))
            },
        )
        .unwrap();
        assert_eq!(observations, 1);
        let session = shared.lock().unwrap();
        let run = session.run.as_ref().unwrap();
        assert_eq!(run.results[0].state, "successful");
        assert_eq!(run.results[1].state, "successful");
        assert_eq!(run.results[2].state, "skipped");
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
    fn preview_cannot_overwrite_an_unconfirmed_installation() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let mut run = fixture();
        run.results[0].state = "running".into();
        save(directory.path(), &run).unwrap();
        let packages = Packages::default();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        assert!(packages
            .preview(&store, &env, String::new(), Vec::new(),)
            .unwrap_err()
            .contains("unconfirmed"));
        let recovered = packages.latest(&store).unwrap().unwrap();
        assert_eq!(recovered.id, run.id);
        assert!(recovered.unresolved());
    }
    #[test]
    fn separate_instances_cannot_dispatch_concurrent_updates() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let first = Packages::default();
        let second = Packages::default();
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
        assert!(Packages::default()
            .latest(&Store {
                directory: directory.path().to_owned()
            })
            .unwrap_err()
            .contains("preserved"));
        assert_eq!(fs::read_to_string(file).unwrap(), "broken");
    }
    crate::run_records::shutdown_test!("packages::tests::forced_shutdown_never_replays_dispatch");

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
    fn verified_package_results_survive_restart_without_a_false_repair_warning() {
        let directory = test_directory();
        let mut run = fixture();
        run.results[0].state = "successful".into();
        run.results[0].message = "Approved versions installed; package database and failed-service checks passed. Application health is not checked.".into();
        run.results[1].state = "failed".into();
        run.results[1].message = "Broken dependencies".into();
        save(directory.path(), &run).unwrap();
        let path = directory.path().join(JOURNAL);
        let mut saved: Run = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let success = "Maintenance completed and verification passed.";
        assert_eq!(saved.results[0].message, success);
        assert!(saved.results[1].message.contains("needs attention"));

        saved.results[0].message = saved.results[1].message.clone();
        fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
        for read_only in [true, false] {
            let loaded = read_journal(directory.path(), read_only).unwrap().unwrap();
            assert_eq!(loaded.results[0].message, success);
            assert_eq!(loaded.results[1].message, saved.results[1].message);
        }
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
    fn slow_status_then_network_loss_is_observed_but_never_replayed_after_window_close() {
        let directory = test_directory();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let shared = Arc::new(Mutex::new(Session {
            run: Some(fixture()),
            ..Default::default()
        }));
        let mut calls = Vec::new();
        execute(&shared, directory.path(), &env, "apply", |_, _, action, _, _| {
            calls.push(action.to_owned());
            match action {
                "apply" => Ok(json!({"state": "running"})),
                "status" => {
                    let durable: Run =
                        serde_json::from_slice(&fs::read(directory.path().join(JOURNAL)).unwrap())
                            .unwrap();
                    assert_eq!(durable.results[0].state, "running");
                    std::thread::sleep(Duration::from_millis(50));
                    Err("SSH connection lost".into())
                }
                _ => panic!("unexpected dispatch"),
            }
        }).unwrap();
        assert_eq!(calls, ["apply", "status"]);
        {
            let mut session = shared.lock().unwrap();
            let run = session.run.as_mut().unwrap();
            assert_eq!(run.results[0].state, "unknown");
            assert_eq!(run.results[1].state, "skipped");
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            let start = ((now / 60 + 720) % 1440) as u16;
            run.window = Some(crate::maintenance_window::Window {
                zone: "UTC".into(),
                start_minute: start,
                end_minute: (start + 1) % 1440,
            });
            run.results[1].state = "ready".into();
        }
        execute(&shared, directory.path(), &env, "status", |_, _, action, _, _| {
            calls.push(action.to_owned());
            Ok(json!({"state":"successful"}))
        }).unwrap();
        assert_eq!(calls, ["apply", "status", "status"]);
        execute(&shared, directory.path(), &env, "apply", |_, _, _, _, _| {
            panic!("closed window dispatched a new host")
        }).unwrap();
        let session = shared.lock().unwrap();
        let run = session.run.as_ref().unwrap();
        assert_eq!(run.results[0].state, "successful");
        assert_eq!(run.results[1].state, "skipped");
        assert!(run.results[1].message.contains("closed"));
    }

    #[test]
    fn canary_dispatches_only_the_selected_host_until_continuation() {
        let directory = test_directory();
        let mut run = fixture();
        let canary = run.results[1].host.id.clone();
        let other = run.results[0].host.id.clone();
        run.canary_host_id = Some(canary.clone());
        let shared = Arc::new(Mutex::new(Session {
            run: Some(run),
            ..Default::default()
        }));
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        let mut contacted = Vec::new();
        execute(
            &shared,
            directory.path(),
            &env,
            "canary",
            |host, _, action, _, _| {
                assert_eq!(action, "apply");
                contacted.push(host.id.clone());
                Ok(json!({"state": "successful"}))
            },
        )
        .unwrap();
        assert_eq!(contacted, [canary]);
        assert_eq!(
            shared.lock().unwrap().run.as_ref().unwrap().results[0].state,
            "ready"
        );
        execute(
            &shared,
            directory.path(),
            &env,
            "apply",
            |host, _, _, _, _| {
                contacted.push(host.id.clone());
                Ok(json!({"state": "successful"}))
            },
        )
        .unwrap();
        assert_eq!(contacted[1..], [other]);
    }

    #[test]
    fn stop_after_current_host_does_not_cancel_the_current_transaction() {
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
    fn exclusions_remove_targets_and_invalidate_review_on_change() {
        let directory = test_directory();
        let store = Store { directory: directory.path().to_owned() };
        let mut run = fixture();
        let mut settings = run.results.pop().unwrap().host.settings;
        settings.maintenance_exclusion = Some("Backup in progress".into());
        let excluded = store.save(None, settings.clone()).unwrap();
        let error = inventory::maintenance_targets(vec![excluded.clone()]).unwrap_err();
        assert!(error.contains("Backup in progress"));
        let (eligible, exclusions) = inventory::maintenance_targets(vec![run.results[0].host.clone(), excluded.clone()]).unwrap();
        assert_eq!(eligible.len(), 1);
        assert_eq!(exclusions[0].id, excluded.id);
        store.verify_exclusions(&exclusions).unwrap();
        settings.maintenance_exclusion = None;
        store.save(Some(excluded.id), settings).unwrap();
        assert!(store.verify_exclusions(&exclusions).is_err());
    }

    #[test]
    fn a_stale_or_missing_preview_never_starts_a_worker() {
        let directory = test_directory();
        let store = Store {
            directory: directory.path().to_owned(),
        };
        let packages = Packages::default();
        let env = Environment {
            home: directory.path().to_owned(),
            agent_socket: None,
        };
        assert!(packages
            .apply(&store, &env, "anything", None, None, None)
            .is_err());
        let mut run = fixture();
        run.phase = "review".into();
        run.active = false;
        for result in &mut run.results {
            result.host = store.save(None, result.host.settings.clone()).unwrap();
        }
        let id = run.id.clone();
        run.dependencies = true;
        packages.session.lock().unwrap().run = Some(run.clone());
        assert!(packages.apply(&store, &env, &id, None, None, None).unwrap_err().contains("cannot be installed"));
        run.dependencies = false;
        packages.session.lock().unwrap().run = Some(run);
        assert!(packages
            .apply(&store, &env, &id, None, None, None)
            .unwrap_err()
            .contains("expired"));
        assert!(!packages.latest(&store).unwrap().unwrap().active);
    }
    #[test]
    fn package_helper_regressions() {
        let status = std::process::Command::new("/usr/bin/python3")
            .args([
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "tests",
                "-p",
                "test_ubuntu_packages.py",
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[test]
    #[ignore = "requires /usr/bin/ansible; uses only an unprivileged local connection"]
    fn live_package_ansible_protocol_refuses_unprivileged_updates() {
        assert_ne!(inventory::uid(), 0, "Never run this fixture as root");
        for action in ["preview", "apply", "status"] {
            let root = automation::private_root().unwrap();
            let result = invoke_script(
                root.path(),
                json!({"ansible_connection":"ansible.builtin.local", "ansible_become":false,
                "ansible_remote_tmp":root.path().join("remote").to_string_lossy()}),
                action,
                &uuid::Uuid::new_v4().to_string(),
                "",
            )
            .unwrap();
            assert_eq!(
                result["state"],
                if action == "preview" {
                    "failed"
                } else {
                    "unknown"
                }
            );
            assert_eq!(result["message"], "Root or passwordless sudo is required.");
        }
    }
}
