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
static HISTORY_WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub id: String,
    pub action: &'static str,
    pub state: String,
    pub archived_at: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    id: String,
    state: String,
    archived_at: u64,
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
        _ => serde_json::from_reader(inventory::protected_file(path, true)?.take(16 * 1024))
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
        },
    );
    entries.truncate(HISTORY_LIMIT);
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut file, &entries).map_err(|e| e.to_string())?;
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
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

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
