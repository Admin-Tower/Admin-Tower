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

#[cfg(test)]
pub(crate) fn kill_at_checkpoint(test: &str, directory: &Path, after_dispatch: bool) {
    use std::process::Command;
    use std::time::{Duration, Instant};
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("AT_CRASH_FIXTURE", directory)
        .env("AT_AFTER_DISPATCH", if after_dispatch { "1" } else { "0" })
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !directory.join("checkpoint").exists() {
        assert!(child.try_wait().unwrap().is_none(), "fixture exited early");
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("fixture did not reach checkpoint");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

// Both controllers must obey the same dispatch boundary and recovery rules.
#[cfg(test)]
macro_rules! shutdown_test {
    ($test:literal) => {
    #[test]
    fn forced_shutdown_never_replays_dispatch() {
        if let Some(root) = std::env::var_os("AT_CRASH_FIXTURE") {
            let directory = Path::new(&root);
            let mut session = Session::default();
            initialize(&mut session, directory).unwrap();
            let run = fixture();
            save(directory, &run).unwrap();
            session.run = Some(run);
            let checkpoint = || -> ! {
                fs::write(directory.join("checkpoint"), b"ready").unwrap();
                std::thread::sleep(std::time::Duration::from_secs(20));
                panic!("parent did not terminate fixture")
            };
            if std::env::var("AT_AFTER_DISPATCH").unwrap() == "0" {
                checkpoint();
            }
            let env = Environment { home: directory.into(), agent_socket: None };
            execute(&Arc::new(Mutex::new(session)), directory, &env, "apply", |_, _, action, id, _| {
                assert_eq!(action, "apply");
                fs::write(directory.join("receipt"), id).unwrap();
                checkpoint()
            }).unwrap();
            unreachable!();
        }

        for dispatched in [false, true] {
            let temp = test_directory();
            let directory = temp.path();
            $crate::run_records::kill_at_checkpoint(
                $test, directory, dispatched,
            );
            let mut session = Session::default();
            initialize(&mut session, directory).unwrap();
            assert_eq!(session.recovery_pending, dispatched);
            let run = session.run.as_ref().unwrap();
            assert!(!run.active);
            assert_eq!(run.results[1].state, "skipped");
            assert_eq!(run.results[0].state, if dispatched { "unknown" } else { "skipped" });
            let receipt = fs::read_to_string(directory.join("receipt")).ok();
            assert_eq!(receipt.as_deref(), dispatched.then_some(run.id.as_str()));
            let env = Environment { home: directory.into(), agent_socket: None };
            let mut calls = 0;
            execute(&Arc::new(Mutex::new(session)), directory, &env, "status", |_, _, mode, id, _| {
                assert_eq!(mode, "status");
                assert_eq!(Some(id), receipt.as_deref());
                calls += 1;
                Ok(json!({"state": "unknown"}))
            }).unwrap();
            assert_eq!(calls, usize::from(dispatched));
        }
    }

    };
}
#[cfg(test)]
pub(crate) use shutdown_test;
