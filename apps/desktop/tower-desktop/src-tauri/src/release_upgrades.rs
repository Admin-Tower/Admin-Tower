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
    id: String,
    host: Host,
    current: String,
    target: String,
    approved_at: u64,
    state: String,
    message: String,
    #[serde(default, skip_deserializing)]
    logs: String,
}

fn journal(store: &Store) -> PathBuf {
    store.directory.join("release-upgrade.json")
}

pub(crate) fn lock(store: &Store) -> Result<File> {
    inventory::private_dir(&store.directory)?;
    let path = store.directory.join("release-upgrade.lock");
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
        return Err(
            "Another release upgrade request is processing. Try refreshing shortly.".into(),
        );
    }
    Ok(file)
}

fn save(path: &Path, run: &Run, replace: bool) -> Result<()> {
    let parent = path
        .parent()
        .ok_or("Missing release upgrade journal directory.")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let mut durable = run.clone();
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
    serde_json::from_reader(file.take(64 * 1024))
        .map(Some)
        .map_err(|_| "The release upgrade journal could not be read.".into())
}

impl Run {
    pub(crate) fn terminal(&self) -> bool {
        matches!(self.state.as_str(), "successful" | "failed")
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
        let worker = if action == "launch" {
            SOURCE.as_str()
        } else {
            ""
        };
        let result = ansible::invoke(
            root.path(),
            variables,
            "ansible.builtin.command",
            json!({"argv": ["/usr/bin/python3", "-c", SOURCE.as_str(), action, self.id,
                self.current, self.target, self.approved_at.to_string(), worker],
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
            "upgrading" | "rebooting" | "successful" | "failed" | "unknown"
        ) {
            return Err("Invalid upgrade state.".into());
        }
        self.state = state.into();
        self.message = result["message"]
            .as_str()
            .ok_or("Missing upgrade message.")?
            .into();
        Ok(())
    }
}

pub fn start(
    store: &Store,
    env: &Environment,
    id: &str,
    host_revision: &str,
    current: &str,
    target: &str,
    check_maintenance: impl FnOnce() -> Result<()>,
) -> Result<Run> {
    let _guard = lock(store)?;
    check_maintenance()?;
    let previous = latest(store)?;
    if previous.as_ref().is_some_and(|run| !run.terminal()) {
        return Err("An upgrade is unresolved. Refresh its status before starting another.".into());
    }
    let host = store.get(id)?;
    if crate::upgrade_readiness::host_revision(&host) != host_revision {
        return Err("The saved host changed. Check readiness again.".into());
    }
    let assessment = crate::upgrade_readiness::assess(&host, env);
    if !assessment.matches_review(current, target) {
        return Err(assessment.review_failure());
    }
    if crate::upgrade_readiness::host_revision(&store.get(id)?) != host_revision {
        return Err("The saved host changed. Check readiness again.".into());
    }
    let mut run = Run {
        id: uuid::Uuid::new_v4().to_string(),
        host,
        current: current.into(),
        target: target.into(),
        approved_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs(),
        state: "unknown".into(),
        message: "Dispatch is unconfirmed. Refresh status.".into(),
        logs: String::new(),
    };
    let path = journal(store);
    save(&path, &run, previous.is_some())?;
    match run.remote(env, "launch") {
        Ok(result) => {
            run.accept(result)?;
            save(&path, &run, true)?;
        }
        Err(error) => {
            log::warn!("Release upgrade dispatch is unconfirmed: {error}");
        }
    }
    Ok(run)
}

pub fn refresh(store: &Store, env: &Environment) -> Result<Option<Run>> {
    let _guard = lock(store)?;
    let Some(mut run) = latest(store)? else {
        return Ok(None);
    };
    if !run.terminal() {
        if let Ok(result) = run.remote(env, "status") {
            run.accept(result)?;
            if run.state == "successful" {
                if let Some(check) = &run.host.settings.maintenance_check {
                    if let Err(error) = check.run(&run.host, env) {
                        run.state = "failed".into();
                        run.message = format!(
                            "Ubuntu upgraded, but the application health check failed. {error}"
                        );
                    }
                }
            }
            save(&journal(store), &run, true)?;
        } else {
            run.message =
                "Waiting to reconnect and verify the host. The upgrade remains unresolved.".into();
        }
    }
    if let Ok(result) = run.remote(env, "logs") {
        run.logs = result["logs"].as_str().unwrap_or_default().into();
    }
    Ok(Some(run))
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    maintenance_check: Some(crate::maintenance_health::Check::Service {
                        target: "systemd-networkd.service".into(),
                    }),
                },
            )
            .unwrap();
        let current = std::env::var("ADMIN_TOWER_UPGRADE_CURRENT").unwrap();
        let target = std::env::var("ADMIN_TOWER_UPGRADE_EXPECT_TARGET").unwrap();
        let revision = crate::upgrade_readiness::host_revision(&host);
        let run = start(&store, &env, &host.id, &revision, &current, &target, || {
            Ok(())
        })
        .unwrap();
        println!("{}: {}", run.id, run.message);
        assert_eq!(run.state, "upgrading");
        assert!(
            start(&store, &env, &host.id, &revision, &current, &target, || Ok(
                ()
            ))
            .is_err()
        );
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
}
