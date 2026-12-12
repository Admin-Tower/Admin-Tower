//! Automatic and manual local Ansible/Nmap scans, independent of SSH and Ping state.
use crate::{
    ansible, automation,
    inventory::{Host, Result, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Common,
    Full,
}
impl Scope {
    fn name(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Full => "full",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Port {
    pub port: u16,
    pub service: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub ports: Vec<Port>,
    pub filtered_ports: Vec<String>,
    pub counts: HashMap<String, u32>,
    pub total: u32,
    pub truncated: bool,
    pub address: String,
    pub origin: String,
    pub source_address: String,
    pub scope: Scope,
    pub selection: String,
    pub scanned_at: u64,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub host_id: String,
    pub address: String,
    pub ssh_port: u16,
    pub active: bool,
    pub scope: Scope,
    pub error: String,
    pub logs: String,
    pub snapshot: Option<Snapshot>,
    pub completed_at: u64,
    pub started_at: u64,
}
#[derive(Clone, Default)]
pub struct Scans {
    runs: Arc<Mutex<HashMap<String, Run>>>,
    closing: Arc<AtomicBool>,
    workers: Arc<Mutex<Vec<thread::JoinHandle<()>>>>,
    scheduler: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
}
const MAX_SCANS: usize = 8;
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn due(host: &Host, run: Option<&Run>, now: u64) -> bool {
    let Some(run) = run else {
        return true;
    };
    if run.active {
        return false;
    }
    host.settings.address != run.address
        || host.settings.port != run.ssh_port
        || now.saturating_sub(run.completed_at) >= 60_000
}
impl Scans {
    pub fn all(&self) -> Result<Vec<Run>> {
        Ok(self
            .runs
            .lock()
            .map_err(|_| "Port scans unavailable.")?
            .values()
            .cloned()
            .map(|mut run| {
                run.logs.clear();
                run
            })
            .collect())
    }
    pub fn startup(&self, directory: PathBuf) -> Result<()> {
        let mut scheduler = self
            .scheduler
            .lock()
            .map_err(|_| "Port scan scheduler unavailable.")?;
        if scheduler.is_some() {
            return Ok(());
        }
        let scans = self.clone();
        *scheduler = Some(
            thread::Builder::new()
                .name("inventory-port-scans".into())
                .spawn(move || {
                    let store = Store { directory };
                    while !scans.closing.load(Ordering::Relaxed) {
                        if let Ok(hosts) = store.list() {
                            let candidates = {
                                let Ok(mut runs) = scans.runs.lock() else {
                                    break;
                                };
                                runs.retain(|id, run| {
                                    run.active || hosts.iter().any(|host| &host.id == id)
                                });
                                let slots = MAX_SCANS
                                    .saturating_sub(runs.values().filter(|run| run.active).count());
                                let mut candidates: Vec<_> = hosts
                                    .iter()
                                    .filter(|host| due(host, runs.get(&host.id), now_ms()))
                                    .collect();
                                // New hosts first, then oldest results. A slow host cannot block the inventory.
                                candidates.sort_by_key(|host| {
                                    runs.get(&host.id).map_or(0, |run| run.completed_at)
                                });
                                candidates
                                    .into_iter()
                                    .take(slots)
                                    .map(|host| host.id.clone())
                                    .collect::<Vec<_>>()
                            };
                            for id in candidates {
                                if scans.closing.load(Ordering::Relaxed) {
                                    break;
                                }
                                if let Err(error) = scans.start(&store, &id, Scope::Common) {
                                    log::debug!("Automatic port scan: {error}");
                                }
                            }
                        }
                        for _ in 0..10 {
                            if scans.closing.load(Ordering::Relaxed) {
                                break;
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                })
                .map_err(|_| "Cannot start automatic port scans.")?,
        );
        Ok(())
    }

    pub fn latest(&self, id: &str) -> Result<Option<Run>> {
        Ok(self
            .runs
            .lock()
            .map_err(|_| "Port scans unavailable.")?
            .get(id)
            .cloned())
    }
    pub fn start(&self, store: &Store, id: &str, scope: Scope) -> Result<Run> {
        let host = store.get(id)?;
        let mut workers = self
            .workers
            .lock()
            .map_err(|_| "Port scan workers unavailable.")?;
        let mut runs = self.runs.lock().map_err(|_| "Port scans unavailable.")?;
        if self.closing.load(Ordering::Relaxed) {
            return Err("Application is closing.".into());
        }
        if runs.get(id).is_some_and(|r| r.active) {
            return Err("A port scan is already running for this host.".into());
        }
        if runs.values().filter(|r| r.active).count() >= MAX_SCANS {
            return Err("Port scan capacity reached. Wait for a running scan to finish.".into());
        }
        let snapshot = runs
            .get(id)
            .filter(|r| r.address == host.settings.address && r.ssh_port == host.settings.port)
            .and_then(|r| r.snapshot.clone());
        let run = Run {
            id: uuid::Uuid::new_v4().to_string(),
            host_id: id.into(),
            address: host.settings.address.clone(),
            ssh_port: host.settings.port,
            active: true,
            scope,
            error: String::new(),
            logs: String::new(),
            snapshot,
            completed_at: 0,
            started_at: now_ms(),
        };
        runs.insert(id.to_string(), run.clone());
        let shared = self.runs.clone();
        let closing = self.closing.clone();
        let accepted = run.clone();
        workers.retain(|worker| !worker.is_finished());
        match thread::Builder::new()
            .name("reachable-ports".into())
            .spawn(move || {
                let result = execute(&host, scope, &closing, &mut |logs| {
                    if let Ok(mut runs) = shared.lock() {
                        if let Some(current) = runs.get_mut(&host.id) {
                            current.logs = logs;
                        }
                    }
                });
                if let Ok(mut runs) = shared.lock() {
                    if let Some(current) = runs.get_mut(&host.id) {
                        current.active = false;
                        current.completed_at = now_ms();
                        match result {
                            Ok(snapshot) => current.snapshot = Some(snapshot),
                            Err(error) => current.error = error,
                        }
                    }
                }
            }) {
            Ok(worker) => workers.push(worker),
            Err(_) => {
                if let Some(current) = runs.get_mut(id) {
                    current.active = false;
                    current.completed_at = now_ms();
                    current.error = "Cannot start port scanner.".into();
                }
                return Err("Cannot start port scanner.".into());
            }
        }
        Ok(accepted)
    }
    pub fn shutdown(&self) {
        self.closing.store(true, Ordering::Relaxed);
        if let Ok(mut scheduler) = self.scheduler.lock() {
            if let Some(worker) = scheduler.take() {
                let _ = worker.join();
            }
        }
        if let Ok(mut workers) = self.workers.lock() {
            for worker in workers.drain(..) {
                let _ = worker.join();
            }
        }
    }
}
fn execute(
    host: &Host,
    scope: Scope,
    closing: &AtomicBool,
    logs: &mut dyn FnMut(String),
) -> Result<Snapshot> {
    let root = automation::private_root()?;
    let helper = root.path().join("port_scan.py");
    fs::write(&helper, include_str!("port_scan.py")).map_err(|e| e.to_string())?;
    // The only Ansible target is local. No SSH credentials or remote execution are involved.
    let value = ansible::invoke_cancellable(
        root.path(),
        json!({"ansible_connection": "local", "ansible_python_interpreter": "/usr/bin/python3", "ansible_become": false}),
        "ansible.builtin.command",
        json!({"argv": ["/usr/bin/python3", helper.to_str().ok_or("Invalid scanner path")?, &host.settings.address, scope.name(), &host.settings.port.to_string()]}),
        Duration::from_secs(if matches!(scope, Scope::Full) {
            650
        } else {
            45
        }),
        logs,
        &|| closing.load(Ordering::Relaxed),
    )?;
    serde_json::from_str(
        value["stdout"]
            .as_str()
            .ok_or("Missing port scan result.")?,
    )
    .map_err(|_| "Invalid port scan result.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local loopback sockets, ansible and nmap; never scans remote hosts"]
    fn live_ansible_port_scan_local_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = Host {
            id: uuid::Uuid::new_v4().to_string(),
            settings: crate::inventory::HostInput {
                name: "Loopback fixture".into(),
                address: "127.0.0.1".into(),
                username: "unused".into(),
                port: listener.local_addr().unwrap().port(),
                tags: Vec::new(),
                maintenance_note: None,
                maintenance_exclusion: None,
                console_url: None,
                jump_host: None,
                maintenance_check: None,
                authentication: crate::inventory::Authentication::KeyFile {
                    filename: "unused".into(),
                },
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().join("inventory"),
        };
        let host = store.save(None, host.settings).unwrap();
        let scans = Scans::default();
        scans.startup(store.directory.clone()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(50);
        let completed = loop {
            if let Some(run) = scans.latest(&host.id).unwrap() {
                if !run.active {
                    break run;
                }
            }
            if std::time::Instant::now() >= deadline {
                scans.shutdown();
                panic!("Automatic scan did not finish");
            }
            thread::sleep(Duration::from_millis(100));
        };
        scans.shutdown();
        assert!(completed.error.is_empty(), "{}", completed.error);
        assert!(!due(&host, Some(&completed), now_ms()));
        let result = completed.snapshot.unwrap();
        assert_eq!(result.address, "127.0.0.1");
        assert!(result
            .ports
            .iter()
            .any(|port| port.port == host.settings.port));
        assert_eq!(result.counts.values().sum::<u32>(), result.total);
        assert!(
            execute(&host, Scope::Common, &AtomicBool::new(true), &mut |_| {})
                .unwrap_err()
                .contains("cancelled")
        );
    }
    #[test]
    fn scan_admission_is_per_host_bounded_and_stops_at_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().join("inventory"),
        };
        let host = store
            .save(
                None,
                crate::inventory::HostInput {
                    name: "Fixture".into(),
                    address: "192.0.2.1".into(),
                    username: "unused".into(),
                    port: 22,
                    tags: Vec::new(),
                    maintenance_note: None,
                    maintenance_exclusion: None,
                    console_url: None,
                    jump_host: None,
                    maintenance_check: None,
                    authentication: crate::inventory::Authentication::KeyFile {
                        filename: "unused".into(),
                    },
                },
            )
            .unwrap();
        let scans = Scans::default();
        let run = Run {
            id: "scan".into(),
            host_id: host.id.clone(),
            address: host.settings.address.clone(),
            ssh_port: 22,
            active: true,
            scope: Scope::Common,
            error: String::new(),
            logs: String::new(),
            snapshot: None,
            completed_at: 0,
            started_at: now_ms(),
        };
        assert!(due(&host, None, 100_000));
        assert!(!due(&host, Some(&run), 100_000));
        let completed = Run {
            active: false,
            completed_at: 100_000,
            ..run.clone()
        };
        assert!(!due(&host, Some(&completed), 159_999));
        assert!(due(&host, Some(&completed), 160_000));
        let mut edited = host.clone();
        edited.settings.name = "Renamed".into();
        assert!(!due(&edited, Some(&completed), 100_001));
        edited.settings.port = 2222;
        assert!(due(&edited, Some(&completed), 100_001));
        scans
            .runs
            .lock()
            .unwrap()
            .insert(host.id.clone(), run.clone());
        assert!(scans
            .start(&store, &host.id, Scope::Common)
            .unwrap_err()
            .contains("already"));
        scans.runs.lock().unwrap().remove(&host.id);
        for id in 0..MAX_SCANS {
            scans
                .runs
                .lock()
                .unwrap()
                .insert(id.to_string(), run.clone());
        }
        assert!(scans
            .start(&store, &host.id, Scope::Common)
            .unwrap_err()
            .contains("capacity"));
        scans.shutdown();
        assert!(scans
            .start(&store, &host.id, Scope::Common)
            .unwrap_err()
            .contains("closing"));
        assert!(serde_json::from_str::<Scope>("\"arbitrary\"").is_err());
    }
    #[test]
    fn parser_and_scope_regressions() {
        assert!(std::process::Command::new("/usr/bin/python3")
            .args([
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "tests",
                "-p",
                "test_port_scan.py"
            ])
            .status()
            .unwrap()
            .success());
    }
}
