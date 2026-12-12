use crate::inventory::{self, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const HISTORY_LIMIT: usize = 20;
const MAX_HISTORY_BYTES: u64 = 1024 * 1024;

// Unknown or future states must never disappear under the closed-run limit.
fn closed(state: &str) -> bool {
    matches!(state, "successful" | "succeeded" | "restored" | "failed" | "skipped"
        | "cancelled" | "unreachable" | "timed-out" | "ready")
}
static HISTORY_WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Transition {
    state: String,
    at: u64,
}

pub(crate) fn record(events: &mut Vec<Transition>, state: &str) {
    if events.last().is_some_and(|last| last.state == state) {
        return;
    }
    if events.len() >= 32 {
        events.drain(..events.len() - 31);
    }
    events.push(Transition {
        state: state.into(),
        at: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
    });
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    name: String,
    address: String,
    port: u16,
    approved_at: Option<u64>,
    kernel: bool,
    #[serde(default)]
    transitions: Vec<Transition>,
    #[serde(default)]
    checks: crate::maintenance_health::Outcomes,
}

impl Snapshot {
    pub(crate) fn new(host: &inventory::Host, approved_at: Option<u64>, kernel: bool) -> Self {
        Self {
            name: host.settings.name.clone(),
            address: host.settings.address.clone(),
            port: host.settings.port,
            approved_at,
            kernel,
            transitions: Vec::new(),
            checks: Default::default(),
        }
    }

    pub(crate) fn with_evidence(
        mut self,
        transitions: &[Transition],
        checks: &crate::maintenance_health::Outcomes,
    ) -> Self {
        self.transitions = transitions.to_vec();
        self.checks = checks.clone();
        self
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub id: String,
    pub action: &'static str,
    pub state: String,
    pub archived_at: Option<u64>,
    pub snapshot: Option<Snapshot>,
    pub archived: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    id: String,
    state: String,
    archived_at: u64,
    #[serde(default)]
    snapshot: Option<Snapshot>,
}

fn path(directory: &Path, host_id: &str, action: &str) -> Result<PathBuf> {
    inventory::validate_id(host_id)?;
    Ok(directory
        .join("maintenance-history")
        .join(format!("{host_id}-{action}.json")))
}

fn load(path: &Path) -> Result<Vec<Stored>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        _ => serde_json::from_reader(inventory::protected_file(path, true)?.take(MAX_HISTORY_BYTES))
            .map_err(|_| "Cannot read maintenance history.".into()),
    }
}

pub(crate) fn archive(
    directory: &Path,
    host_id: &str,
    action: &'static str,
    id: &str,
    state: &str,
) -> Result<()> {
    archive_snapshot(directory, host_id, action, id, state, None)
}

pub(crate) fn archive_snapshot(
    directory: &Path,
    host_id: &str,
    action: &'static str,
    id: &str,
    state: &str,
    snapshot: Option<Snapshot>,
) -> Result<()> {
    let _guard = HISTORY_WRITE
        .lock()
        .map_err(|_| "Maintenance history is unavailable.")?;
    inventory::validate_id(id)?;
    let path = path(directory, host_id, action)?;
    let parent = path.parent().expect("history directory");
    inventory::private_dir(parent)?;
    let mut entries = load(&path)?;
    if entries.iter().any(|entry| entry.id == id) {
        return Ok(());
    }
    let archived_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    entries.insert(
        0,
        Stored {
            id: id.into(),
            state: state.into(),
            archived_at,
            snapshot,
        },
    );
    let mut completed = 0;
    entries.retain(|entry| {
        if !closed(&entry.state) {
            return true;
        }
        completed += 1;
        completed <= HISTORY_LIMIT
    });
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut file, &entries).map_err(|e| e.to_string())?;
    if file.as_file().metadata().map_err(|e| e.to_string())?.len() > MAX_HISTORY_BYTES {
        return Err("History exceeds the storage limit. Preserve unresolved runs and review the profile before continuing.".into());
    }
    file.flush()
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(&path).map_err(|e| e.to_string())?;
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|e| e.to_string())
}

pub(crate) fn for_host(
    directory: &Path,
    host_id: &str,
    action: &'static str,
) -> Result<Vec<Entry>> {
    Ok(load(&path(directory, host_id, action)?)?
        .into_iter()
        .map(|stored| Entry {
            id: stored.id,
            action,
            state: stored.state,
            archived_at: Some(stored.archived_at),
            archived: true,
            snapshot: stored.snapshot,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_preserve_changes_without_repeated_polls() {
        let mut events = Vec::new();
        for state in ["ready", "launching", "running", "running", "unknown", "successful"] {
            record(&mut events, state);
        }
        assert_eq!(events.iter().map(|event| event.state.as_str()).collect::<Vec<_>>(),
            ["ready", "launching", "running", "unknown", "successful"]);
        for _ in 0..20 {
            record(&mut events, "failed");
            record(&mut events, "restored");
        }
        assert_eq!(events.len(), 32);
        assert_eq!(events.last().unwrap().state, "restored");
    }

    #[test]
    fn closed_retention_never_evicts_active_or_unresolved_records() {
        let directory = tempfile::tempdir().unwrap();
        let host = uuid::Uuid::new_v4().to_string();
        let protected = ["launching", "running", "unknown", "recovery-required", "upgrading", "rebooting", "future"];
        for state in protected {
            archive(directory.path(), &host, "packages", &uuid::Uuid::new_v4().to_string(), state).unwrap();
        }
        for _ in 0..HISTORY_LIMIT + 5 {
            archive(directory.path(), &host, "packages", &uuid::Uuid::new_v4().to_string(), "successful").unwrap();
        }
        let history = for_host(directory.path(), &host, "packages").unwrap();
        assert_eq!(history.len(), HISTORY_LIMIT + protected.len());
        for state in protected {
            assert!(history.iter().any(|entry| entry.state == state));
        }
    }

    #[test]
    fn archived_snapshot_remains_bound_to_the_original_run() {
        let directory = tempfile::tempdir().unwrap();
        let host = uuid::Uuid::new_v4().to_string();
        let first = uuid::Uuid::new_v4().to_string();
        let next = uuid::Uuid::new_v4().to_string();
        let snapshot = Snapshot {
            name: "Original".into(),
            address: "192.0.2.1".into(),
            port: 2222,
            approved_at: Some(123),
            kernel: true,
            transitions: Vec::new(),
            checks: Default::default(),
        };
        archive_snapshot(directory.path(), &host, "packages", &first, "successful", Some(snapshot)).unwrap();
        archive(directory.path(), &host, "packages", &next, "failed").unwrap();
        let entries = for_host(directory.path(), &host, "packages").unwrap();
        let entry = entries.iter().find(|e| e.id == first).unwrap();
        assert!(entry.archived);
        assert_eq!(entry.state, "successful");
        let saved = entry.snapshot.as_ref().unwrap();
        assert_eq!(saved.name, "Original");
        assert_eq!(saved.approved_at, Some(123));
        assert!(saved.kernel);
    }

    #[test]
    fn archive_survives_reload_and_is_bounded_per_host_and_action() {
        let directory = tempfile::tempdir().unwrap();
        let first = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let other_run = uuid::Uuid::new_v4().to_string();
        archive(
            directory.path(),
            &second,
            "reboot",
            &other_run,
            "successful",
        )
        .unwrap();
        let mut ids = Vec::new();
        for _ in 0..=HISTORY_LIMIT {
            let id = uuid::Uuid::new_v4().to_string();
            archive(directory.path(), &first, "reboot", &id, "successful").unwrap();
            ids.push(id);
        }
        archive(
            directory.path(),
            &first,
            "reboot",
            ids.last().unwrap(),
            "failed",
        )
        .unwrap();
        let saved = for_host(directory.path(), &first, "reboot").unwrap();
        assert_eq!(saved.len(), HISTORY_LIMIT);
        assert_eq!(saved[0].id, *ids.last().unwrap());
        assert_eq!(saved[0].state, "successful");
        assert!(saved.iter().all(|entry| entry.id != ids[0]));
        assert_eq!(
            for_host(directory.path(), &second, "reboot").unwrap()[0].id,
            other_run
        );
        assert!(for_host(directory.path(), &first, "packages")
            .unwrap()
            .is_empty());
    }
}
