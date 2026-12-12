//! Immutable imports of pre-versioned journals. Current journals remain authoritative.
use crate::inventory::{self, Result};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub(crate) fn persistence_error(error: String) -> String {
    format!("Could not save the maintenance journal ({error}). Check free disk space and private profile permissions. Preserve the journal, restart Admin-Tower and verify the host before retrying.")
}

pub(crate) fn import_once(directory: &Path, action: &str, id: &str, bytes: &[u8]) -> Result<()> {
    inventory::validate_id(id)?;
    let parent = directory.join("maintenance-runs").join("imported-v1");
    inventory::private_dir(&parent)?;
    let path = parent.join(format!("{action}-{id}.json"));
    if path.try_exists().map_err(|e| e.to_string())? {
        let mut existing = Vec::new();
        inventory::protected_file(&path, true)?
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut existing)
            .map_err(|e| e.to_string())?;
        if existing != bytes {
            return Err(
                "A different journal already exists for this run. Both copies preserved.".into(),
            );
        }
    } else {
        let mut temporary = tempfile::NamedTempFile::new_in(&parent).map_err(|e| e.to_string())?;
        temporary
            .write_all(bytes)
            .and_then(|_| temporary.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temporary
            .persist_noclobber(path)
            .map_err(|e| e.to_string())?;
    }
    for dir in [parent.as_path(), parent.parent().unwrap(), directory] {
        File::open(dir)
            .and_then(|file| file.sync_all())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
