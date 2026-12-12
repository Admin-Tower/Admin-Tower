use crate::{
    inventory::{Host, HostInput, Result, Store},
    ssh::{self, Environment, IdentityOptions, Terminal},
};
use std::sync::{Arc, Mutex};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::State;

pub struct Backend {
    pub store: Store,
    pub environment: Environment,
    pub operations: Mutex<()>,
    pub htop: crate::htop::Sessions,
    pub automation: crate::automation::Automation,
    pub packages: crate::packages::Packages,
    pub reboots: crate::reboots::Reboots,
    pub port_scans: crate::port_scans::Scans,
    pub disk_queries: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[tauri::command]
pub(crate) async fn notify_maintenance<R: tauri::Runtime>(
    window: tauri::Window<R>,
    action: String,
    outcome: String,
) -> Result<bool> {
    let title = match action.as_str() {
        "packages" => "Package maintenance",
        "kernel" => "Kernel maintenance",
        "reboot" => "Reboot",
        "release-upgrade" => "Release upgrade",
        _ => return Err("Invalid maintenance notification action.".into()),
    };
    let body = match outcome.as_str() {
        "review" => "A saved maintenance template is due for review.",
        "completed" => "Maintenance completed.",
        "blocked" => "Maintenance needs attention.",
        "unresolved" => "The maintenance outcome is unconfirmed.",
        _ => return Err("Invalid maintenance notification outcome.".into()),
    };
    let button = if outcome == "review" { "--action=review=Open template" } else { "--action=review=Open run" };
    let selected = tauri::async_runtime::spawn_blocking(move || -> std::result::Result<bool, &'static str> {
        let output = std::process::Command::new("/usr/bin/timeout")
            .args([
                "30s",
                "/usr/bin/notify-send",
                "--app-name=Admin Tower",
                "--expire-time=20000",
                button,
                title,
                body,
            ])
            .output()
            .map_err(|_| "Desktop notifications are unavailable.")?;
        if output.status.code() == Some(124) {
            return Ok(false);
        }
        if !output.status.success() {
            return Err("Desktop notifications require notify-send with action support.");
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim() == "review")
    })
    .await
    .map_err(|_| "Desktop notifications are unavailable.")?
    .map_err(str::to_owned)?;
    if selected {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    Ok(selected)
}

#[tauri::command]
pub async fn start_release_upgrade(
    state: State<'_, Arc<Backend>>,
    host_id: String,
    host_revision: String,
    current: String,
    target: String,
    recovery_confirmed: bool,
) -> Result<crate::release_upgrades::Run> {
    if !recovery_confirmed {
        return Err("Confirm the recovery checkpoint and console before approval.".into());
    }
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::release_upgrades::start(
            &backend.store,
            &backend.environment,
            &host_id,
            &host_revision,
            &current,
            &target,
            |host| {
                let targets = std::slice::from_ref(host);
                backend.ensure_packages_idle(targets)?;
                backend.ensure_reboots_idle(targets)
            },
        )
    })
    .await
    .map_err(|_| "Upgrade dispatch is unconfirmed. Refresh its status.".to_owned())?
}

#[tauri::command]
pub fn latest_release_upgrade(
    state: State<'_, Arc<Backend>>,
) -> Result<Option<crate::release_upgrades::Run>> {
    crate::release_upgrades::latest(&state.store)
}

#[tauri::command]
pub(crate) async fn maintenance_history(
    state: State<'_, Arc<Backend>>,
    host_id: String,
) -> Result<Vec<crate::maintenance_history::Entry>> {
    blocking(state.inner().clone(), move |backend| {
        let mut history = maintenance_index(backend, [host_id.clone()])?;
        Ok(history.remove(&host_id).unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub(crate) async fn search_maintenance_history(
    state: State<'_, Arc<Backend>>,
) -> Result<HashMap<String, Vec<crate::maintenance_history::Entry>>> {
    blocking(state.inner().clone(), |backend| {
        maintenance_index(backend, backend.store.list()?.into_iter().map(|host| host.id))
    })
    .await
}

fn maintenance_index(
    backend: &Backend,
    host_ids: impl IntoIterator<Item = String>,
) -> Result<HashMap<String, Vec<crate::maintenance_history::Entry>>> {
    use crate::maintenance_history::{self, Entry};
    let mut history: HashMap<String, Vec<Entry>> =
        host_ids.into_iter().map(|id| (id, Vec::new())).collect();
    if let Some(run) = backend.packages.inspect(&backend.store)? {
        for result in run.results {
            if let Some(entries) = history.get_mut(&result.host.id) {
                entries.push(Entry {
                    id: run.id.clone(),
                    action: "packages",
                    archived: false,
                    snapshot: Some(maintenance_history::Snapshot::new(
                        &result.host,
                        run.approved_at,
                        run.kernel,
                    ).with_evidence(&result.transitions, &result.health_outcomes)),
                    state: result.state,
                    archived_at: result.plan.map(|plan| plan.created_at),
                });
            }
        }
    }
    if let Some(run) = backend.reboots.inspect(&backend.store)? {
        for result in run.results {
            if let Some(entries) = history.get_mut(&result.host.id) {
                entries.push(Entry {
                    id: run.id.clone(),
                    action: "reboot",
                    archived: false,
                    snapshot: Some(maintenance_history::Snapshot::new(
                        &result.host,
                        run.approved_at,
                        false,
                    ).with_evidence(&result.transitions, &result.health_outcomes)),
                    state: result.state,
                    archived_at: result.plan.map(|plan| plan.created_at),
                });
            }
        }
    }
    let upgrade = crate::release_upgrades::latest(&backend.store)?;
    for (host_id, entries) in &mut history {
        entries.extend(upgrade.as_ref().and_then(|run| run.history_entry(host_id)));
        for action in ["packages", "reboot", "release-upgrade", "ping", "hostname"] {
            let archived = maintenance_history::for_host(&backend.store.directory, host_id, action)?;
            let previous: Vec<_> = archived
                .into_iter()
                .filter(|entry| !entries.iter().any(|current| current.action == entry.action && current.id == entry.id))
                .collect();
            entries.extend(previous);
        }
        entries.sort_by_key(|entry| (entry.archived_at.is_some(), std::cmp::Reverse(entry.archived_at)));
    }
    Ok(history)
}

#[tauri::command]
pub(crate) async fn observe_release_upgrade(
    state: State<'_, Arc<Backend>>,
) -> Result<Option<crate::release_upgrades::Run>> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::release_upgrades::observe(&backend.store, &backend.environment, false)
    })
    .await
    .map_err(|_| "Upgrade status is unconfirmed.".to_owned())?
}

#[tauri::command]
pub async fn refresh_release_upgrade(
    state: State<'_, Arc<Backend>>,
) -> Result<Option<crate::release_upgrades::Run>> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::release_upgrades::refresh(&backend.store, &backend.environment)
    })
    .await
    .map_err(|_| "Upgrade status could not be refreshed.".to_owned())?
}

#[tauri::command]
pub async fn recover_release_upgrade(
    state: State<'_, Arc<Backend>>,
    run_id: String,
) -> Result<crate::release_upgrades::Run> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::release_upgrades::recover(&backend.store, &backend.environment, &run_id)
    })
    .await
    .map_err(|_| "Recovery verification did not complete.".to_owned())?
}

#[tauri::command]
pub async fn check_upgrade_readiness(
    state: State<'_, Arc<Backend>>,
    targets: crate::inventory::AutomationTargets,
) -> Result<Vec<crate::upgrade_readiness::Assessment>> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        static READINESS: Mutex<()> = Mutex::new(());
        let _guard = READINESS
            .try_lock()
            .map_err(|_| "An upgrade readiness check is already running.")?;
        let (_, hosts) = backend.store.automation_snapshot(&targets)?;
        if hosts.len() > 32 {
            return Err("Select up to 32 hosts for an upgrade readiness check.".into());
        }
        let mut results = Vec::with_capacity(hosts.len());
        for batch in hosts.chunks(4) {
            std::thread::scope(|scope| {
                let environment = &backend.environment;
                let jobs: Vec<_> = batch
                    .iter()
                    .map(|host| {
                        scope.spawn(move || crate::upgrade_readiness::assess(host, environment))
                    })
                    .collect();
                for job in jobs {
                    results.push(job.join().map_err(|_| "Upgrade readiness worker failed.")?);
                }
                Ok::<_, String>(())
            })?;
        }
        Ok(results)
    })
    .await
    .map_err(|_| "Upgrade readiness check did not complete.".to_owned())?
}

async fn blocking<T: Send + 'static>(
    backend: Arc<Backend>,
    operation: impl FnOnce(&Backend) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = backend
            .operations
            .lock()
            .map_err(|_| "Inventory is unavailable. Restart Admin-Tower.")?;
        operation(&backend)
    })
    .await
    .map_err(|_| "Native operation did not complete.".to_owned())?
}

#[tauri::command]
pub async fn list_hosts(state: State<'_, Arc<Backend>>, with_facts: Option<bool>) -> Result<Vec<crate::facts::Row>> {
    blocking(state.inner().clone(), move |b| {
        Ok(crate::facts::rows(&b.store, b.store.list()?, with_facts.unwrap_or(false)))
    }).await
}
#[tauri::command]
pub async fn export_inventory_metadata(
    state: State<'_, Arc<Backend>>,
) -> Result<serde_json::Value> {
    blocking(state.inner().clone(), |b| b.store.export_metadata()).await
}
#[tauri::command]
pub async fn backup_inventory(state: State<'_, Arc<Backend>>) -> Result<serde_json::Value> {
    blocking(state.inner().clone(), |b| b.store.backup()).await
}
#[tauri::command]
pub async fn restore_inventory(
    state: State<'_, Arc<Backend>>,
    source: String,
    approved_revision: Option<String>,
) -> Result<crate::inventory::RestorePreview> {
    blocking(state.inner().clone(), move |b| {
        b.store.restore(&source, approved_revision.as_deref())
    })
    .await
}
#[tauri::command]
pub async fn import_inventory_hosts(
    state: State<'_, Arc<Backend>>,
    source: String,
    reviewed_rows: Option<Vec<usize>>,
) -> Result<Vec<crate::inventory::ImportRow>> {
    blocking(state.inner().clone(), move |b| {
        b.store.import_hosts(&source, reviewed_rows.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn open_recovery_console(
    state: State<'_, Arc<Backend>>,
    id: String,
    expected: String,
) -> Result<()> {
    blocking(state.inner().clone(), move |b| {
        let saved = b.store.get(&id)?;
        let mut command = console_command(&saved, &expected)?;
        let status = command
            .status()
            .map_err(|_| "Cannot start the system browser. Check the desktop GIO installation.")?;
        if !status.success() {
            return Err("Cannot open recovery console. Check your default HTTPS browser.".into());
        }
        Ok(())
    })
    .await
}

pub(crate) fn console_command(host: &Host, expected: &str) -> Result<std::process::Command> {
    let saved = host.settings.console_url.as_deref()
        .filter(|value| *value == expected)
        .ok_or("Console link changed. Refresh the host before opening it.")?;
    let url = crate::inventory::console_link(saved)?;
    let mut command = std::process::Command::new("/usr/bin/gio");
    command.args(["open", url.as_str()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Ok(command)
}

#[tauri::command]
pub async fn host_trust(
    state: State<'_, Arc<Backend>>,
    id: String,
) -> Result<ssh::trust::Review> {
    blocking(state.inner().clone(), move |b| {
        ssh::trust::review(&b.environment, &b.store.get(&id)?)
    })
    .await
}

#[tauri::command]
pub async fn save_host(
    state: State<'_, Arc<Backend>>,
    id: Option<String>,
    settings: HostInput,
) -> Result<Host> {
    blocking(state.inner().clone(), move |b| {
        // Existing hosts can retain temporarily unavailable identities; connect always revalidates.
        b.store.save(id, settings)
    })
    .await
}

#[tauri::command]
pub async fn edit_inventory_tag(
    state: State<'_, Arc<Backend>>,
    expected: Vec<Host>,
    tag: String,
    add: bool,
    rules: Vec<(String, String)>,
) -> Result<Vec<Host>> {
    blocking(state.inner().clone(), move |b| {
        b.store.edit_tag(expected, tag, add, rules)
    })
    .await
}

#[tauri::command]
pub async fn delete_host(state: State<'_, Arc<Backend>>, id: String) -> Result<()> {
    blocking(state.inner().clone(), move |b| b.store.delete(&id)).await
}

#[tauri::command]
pub async fn list_identities(state: State<'_, Arc<Backend>>) -> Result<IdentityOptions> {
    blocking(state.inner().clone(), |b| {
        Ok(ssh::identities(&b.environment))
    })
    .await
}

#[tauri::command]
pub fn list_terminals() -> Vec<Terminal> {
    ssh::terminals()
}

#[tauri::command]
pub async fn connect_host(
    state: State<'_, Arc<Backend>>,
    id: String,
    terminal: String,
) -> Result<()> {
    blocking(state.inner().clone(), move |b| {
        ssh::connect(&b.store, &b.environment, &id, &terminal)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands;
    use tauri::{
        test::{get_ipc_response, mock_builder, INVOKE_KEY},
        webview::InvokeRequest,
        WebviewWindowBuilder,
    };

    #[test]
    fn inventory_ipc_is_restricted_to_local_main_window() {
        let directory = tempfile::tempdir().unwrap();
        let app = mock_builder()
            .manage(Arc::new(Backend {
                store: Store {
                    directory: directory.path().join("inventory"),
                },
                environment: Environment {
                    home: directory.path().to_path_buf(),
                    agent_socket: None,
                },
                operations: Mutex::new(()),
                htop: Default::default(),
                automation: Default::default(),
                packages: Default::default(),
                reboots: Default::default(),
                port_scans: Default::default(),
                disk_queries: Default::default(),
            }))
            .invoke_handler(desktop_commands!(handler))
            .build(tauri::generate_context!())
            .unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let other = WebviewWindowBuilder::new(&app, "other", Default::default())
            .build()
            .unwrap();
        let request = |url: &str, cmd: &str| InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: url.parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(
                serde_json::json!({ "sessionId": "missing", "hostId": "missing" }),
            ),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        let local = if cfg!(debug_assertions) {
            "http://localhost:4200"
        } else {
            "tauri://localhost"
        };
        for cmd in [
            "list_hosts",
            "stop_htop",
            "list_host_groups",
            "latest_ping",
            "latest_packages",
            "latest_reboots",
            "latest_port_scan",
            "list_port_scans",
            "search_maintenance_history",
            "export_inventory_metadata",
        ] {
            assert!(get_ipc_response(&main, request(local, cmd)).is_ok());
        }
        let allowed: Vec<String> = serde_json::from_str(
            include_str!("../permissions/hosts.toml")
                .split_once("commands.allow = ").unwrap().1.trim(),
        ).unwrap();
        let names = desktop_commands!(names);
        assert_eq!(names.len(), allowed.len());
        for cmd in names {
            assert!(allowed.iter().any(|entry| entry == cmd), "{cmd}");
            for (window, origin) in [
                (&other, local),
                (&main, "https://untrusted.example"),
                (&main, "https://localhost.untrusted.example"),
            ] {
                let error = get_ipc_response(window, request(origin, cmd)).err()
                    .unwrap_or_else(|| panic!("{cmd} unexpectedly allowed from {origin}"));
                assert!(error.to_string().contains("not allowed"), "{cmd}: {error}");
            }
        }
        for cmd in ["open_recovery_console", "host_trust", "save_host", "connect_host", "edit_inventory_tag",
                    "apply_packages", "apply_reboots", "host_system_batch", "review_host_action"] {
            let mut missing = request(local, cmd);
            missing.body = tauri::ipc::InvokeBody::Json(serde_json::json!({}));
            let error = get_ipc_response(&main, missing).err().unwrap();
            assert!(error.to_string().contains("missing required key"), "{cmd}: {error}");
        }
    }
}

#[derive(serde::Serialize)]
pub struct Observation {
    id: String,
    result: Result<crate::admin::SystemInfo>,
}

#[tauri::command]
pub async fn host_system_batch(
    state: State<'_, Arc<Backend>>,
    ids: Vec<String>,
    progress: tauri::ipc::Channel<Observation>,
) -> Result<()> {
    if ids.is_empty() || ids.len() > 4 || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err("Choose one to four distinct saved hosts.".into());
    }
    for id in &ids { crate::inventory::validate_id(id)?; }
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut hosts: HashMap<_, _> = backend.store.list()?.into_iter().map(|host| (host.id.clone(), host)).collect();
        std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for id in ids {
                let target = hosts.remove(&id);
                let backend = &backend;
                let progress = &progress;
                workers.push(scope.spawn(move || {
                    let result = target.ok_or_else(|| "Host no longer exists.".to_owned())
                        .and_then(|host| crate::admin::observe_system(&backend.store, &backend.environment, host));
                    progress.send(Observation { id, result }).map_err(|_| "Inventory view disconnected.".to_owned())
                }));
            }
            for worker in workers {
                worker.join().map_err(|_| "Inventory observation failed.".to_owned())??;
            }
            Ok(())
        })
    }).await.map_err(|_| "Inventory batch did not complete.".to_owned())?
}

#[tauri::command]
pub async fn host_system_info(
    state: State<'_, Arc<Backend>>,
    id: String,
) -> Result<crate::admin::SystemInfo> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::admin::system_info(&backend.store, &backend.environment, &id)
    })
    .await
    .map_err(|_| "OS query did not complete.".to_owned())?
}

#[tauri::command]
pub async fn inspect_host(
    state: State<'_, Arc<Backend>>,
    id: String,
) -> Result<crate::admin::Overview> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::admin::inspect(&backend.store, &backend.environment, &id)
    })
    .await
    .map_err(|_| "Inspection did not complete.".to_owned())?
}
#[tauri::command]
pub async fn host_evidence(
    state: State<'_, Arc<Backend>>,
    id: String,
    kind: String,
    unit: Option<String>,
) -> Result<serde_json::Value> {
    blocking(state.inner().clone(), move |b| {
        crate::admin::host_evidence(&b.store, &b.environment, &id, &kind, unit.as_deref())
    })
    .await
}
#[tauri::command]
pub async fn service_journal(
    state: State<'_, Arc<Backend>>,
    id: String,
    filter: crate::admin::JournalFilter,
) -> Result<crate::admin::Section> {
    let backend = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::admin::service_journal(&backend.store, &backend.environment, &id, filter)
    })
    .await
    .map_err(|_| "Service journal query did not complete.".to_owned())?
}
#[tauri::command]
pub async fn disk_usage(
    state: State<'_, Arc<Backend>>,
    id: String,
    mount: String,
    request_id: String,
) -> Result<serde_json::Value> {
    crate::inventory::validate_id(&request_id)?;
    let backend = state.inner().clone();
    let stopped = Arc::new(AtomicBool::new(false));
    {
        let mut queries = backend
            .disk_queries
            .lock()
            .map_err(|_| "Disk usage unavailable.")?;
        if queries.len() >= 4 || queries.contains_key(&request_id) {
            return Err("Wait for the current disk queries to finish.".into());
        }
        queries.insert(request_id.clone(), stopped.clone());
    }
    let worker = backend.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        crate::admin::disk_usage(&worker.store, &worker.environment, &id, &mount, &stopped)
    })
    .await;
    if let Ok(mut queries) = backend.disk_queries.lock() {
        queries.remove(&request_id);
    }
    result.map_err(|_| "Disk usage query did not complete.".to_owned())?
}

#[tauri::command]
pub fn cancel_disk_usage(state: State<'_, Arc<Backend>>, request_id: String) -> Result<()> {
    if let Some(flag) = state
        .disk_queries
        .lock()
        .map_err(|_| "Disk usage unavailable.")?
        .get(&request_id)
    {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}
#[tauri::command]
pub async fn review_host_action(
    state: State<'_, Arc<Backend>>,
    id: String,
    action: crate::admin::Action,
) -> Result<crate::admin::Review> {
    blocking(state.inner().clone(), move |b| {
        crate::admin::review(&b.store, &b.environment, &id, action)
    })
    .await
}
#[tauri::command]
pub async fn start_host_action(
    state: State<'_, Arc<Backend>>,
    review_id: String,
    terminal: String,
) -> Result<crate::admin::Job> {
    blocking(state.inner().clone(), move |b| {
        crate::admin::start(&b.store, &b.environment, &review_id, &terminal)
    })
    .await
}
#[tauri::command]
pub async fn get_host_operation(
    state: State<'_, Arc<Backend>>,
    id: String,
    operation_id: String,
) -> Result<crate::admin::Job> {
    blocking(state.inner().clone(), move |b| {
        crate::admin::status(&b.store, &id, &operation_id)
    })
    .await
}

#[tauri::command]
pub async fn start_htop(
    state: State<'_, Arc<Backend>>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<String> {
    blocking(state.inner().clone(), move |b| {
        b.htop.start(&b.store, &b.environment, &id, cols, rows)
    })
    .await
}
#[tauri::command]
pub fn poll_htop(state: State<'_, Arc<Backend>>, session_id: String) -> Result<crate::htop::Frame> {
    state.htop.poll(&session_id)
}
#[tauri::command]
pub fn input_htop(state: State<'_, Arc<Backend>>, session_id: String, data: String) -> Result<()> {
    state.htop.input(&session_id, data)
}
#[tauri::command]
pub fn resize_htop(
    state: State<'_, Arc<Backend>>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<()> {
    state.htop.resize(&session_id, cols, rows)
}
#[tauri::command]
pub fn stop_htop(state: State<'_, Arc<Backend>>, session_id: String) -> Result<()> {
    state.htop.stop(&session_id)
}

#[tauri::command]
pub async fn list_host_groups(
    state: State<'_, Arc<Backend>>,
) -> Result<Vec<crate::inventory::Group>> {
    blocking(state.inner().clone(), |b| b.store.groups()).await
}
#[tauri::command]
pub async fn save_host_group(
    state: State<'_, Arc<Backend>>,
    id: Option<String>,
    name: String,
    member_ids: Vec<String>,
    matching_tag: Option<String>,
) -> Result<crate::inventory::Group> {
    blocking(state.inner().clone(), move |b| {
        if matching_tag.is_some() {
            b.store.save_group_rule(id, name, member_ids, matching_tag)
        } else {
            b.store.save_group(id, name, member_ids)
        }
    })
    .await
}
#[tauri::command]
pub async fn delete_host_group(state: State<'_, Arc<Backend>>, id: String) -> Result<()> {
    blocking(state.inner().clone(), move |b| b.store.delete_group(&id)).await
}
#[tauri::command]
pub async fn ansible_availability() -> Result<String> {
    tauri::async_runtime::spawn_blocking(crate::automation::availability)
        .await
        .map_err(|_| "Availability check failed.")?
}
#[tauri::command]
pub async fn start_quick_ping(
    state: State<'_, Arc<Backend>>,
    host_id: String,
) -> Result<crate::automation::Run> {
    blocking(state.inner().clone(), move |b| {
        b.automation.start_quick(&b.store, &b.environment, host_id)
    })
    .await
}
#[tauri::command]
pub fn latest_quick_ping(
    state: State<'_, Arc<Backend>>,
    host_id: String,
) -> Result<Option<crate::automation::Run>> {
    state.automation.latest_quick(&host_id)
}

#[tauri::command]
pub async fn start_ping(
    state: State<'_, Arc<Backend>>,
    targets: crate::inventory::AutomationTargets,
) -> Result<crate::automation::Run> {
    blocking(state.inner().clone(), move |b| {
        b.automation.start(&b.store, &b.environment, &targets)
    })
    .await
}
#[tauri::command]
pub fn latest_ping(state: State<'_, Arc<Backend>>) -> Result<Option<crate::automation::Run>> {
    state.automation.latest()
}
#[tauri::command]
pub fn cancel_ping(state: State<'_, Arc<Backend>>, run_id: String) -> Result<()> {
    state.automation.cancel(&run_id)
}

#[tauri::command]
pub async fn preview_packages(
    state: State<'_, Arc<Backend>>,
    targets: crate::inventory::AutomationTargets,
    kernel: Option<bool>,
    dependencies: Option<bool>,
) -> Result<crate::packages::Run> {
    blocking(state.inner().clone(), move |b| {
        let _dispatch = crate::release_upgrades::maintenance_lock(&b.store)?;
        let (label, hosts) = b.store.automation_snapshot(&targets)?;
        b.ensure_release_upgrade_idle(&hosts)?;
        b.ensure_reboots_idle(&hosts)?;
        if dependencies == Some(true) {
            b.packages.preview_options(&b.store, &b.environment, label, hosts, kernel == Some(true), true)
        } else if kernel == Some(true) {
            b.packages
                .preview_mode(&b.store, &b.environment, label, hosts, true)
        } else {
            b.packages.preview(&b.store, &b.environment, label, hosts)
        }
    })
    .await
}
#[tauri::command]
pub async fn latest_packages(
    state: State<'_, Arc<Backend>>,
) -> Result<Option<crate::packages::Run>> {
    blocking(state.inner().clone(), |b| {
        b.packages.latest_with_recovery(&b.store, &b.environment)
    })
    .await
}
#[tauri::command]
pub async fn apply_packages(
    state: State<'_, Arc<Backend>>,
    run_id: String,
    window: Option<crate::maintenance_window::Window>,
    canary_host_id: Option<String>,
    batch_policy: Option<crate::packages::BatchPolicy>,
) -> Result<crate::packages::Run> {
    blocking(state.inner().clone(), move |b| {
        let _dispatch = crate::release_upgrades::maintenance_lock(&b.store)?;
        if let Some(run) = b.packages.latest(&b.store)?.filter(|run| run.id == run_id) {
            let hosts: Vec<_> = run.results.into_iter().map(|result| result.host).collect();
            b.ensure_release_upgrade_idle(&hosts)?;
            b.ensure_reboots_idle(&hosts)?;
        }
        b.packages.apply(
            &b.store,
            &b.environment,
            &run_id,
            window,
            canary_host_id,
            batch_policy,
        )
    })
    .await
}
#[tauri::command]
pub async fn refresh_packages(
    state: State<'_, Arc<Backend>>,
    run_id: String,
) -> Result<crate::packages::Run> {
    blocking(state.inner().clone(), move |b| {
        b.packages.refresh(&b.store, &b.environment, &run_id)
    })
    .await
}
#[tauri::command]
pub async fn stop_packages(state: State<'_, Arc<Backend>>, run_id: String) -> Result<()> {
    blocking(state.inner().clone(), move |b| {
        b.packages.stop(&b.store, &run_id)
    })
    .await
}
#[tauri::command]
pub async fn pause_packages(state: State<'_, Arc<Backend>>, run_id: String) -> Result<()> {
    blocking(state.inner().clone(), move |b| {
        b.packages.pause(&b.store, &run_id)
    })
    .await
}

impl Backend {
    fn ensure_release_upgrade_idle(&self, targets: &[Host]) -> Result<()> {
        if crate::release_upgrades::latest(&self.store)?
            .is_some_and(|run| run.conflicts_with(targets))
        {
            return Err(
                "A release upgrade is active or unconfirmed. Refresh its status before maintenance."
                    .into(),
            );
        }
        Ok(())
    }

    fn ensure_reboots_idle(&self, targets: &[Host]) -> Result<()> {
        if self
            .reboots
            .latest(&self.store)?
            .is_some_and(|run| run.conflicts_with(targets))
        {
            return Err("A reboot is active or unconfirmed. Refresh reboot status before package maintenance.".into());
        }
        Ok(())
    }
    fn ensure_packages_idle(&self, targets: &[Host]) -> Result<()> {
        if self
            .packages
            .latest(&self.store)?
            .is_some_and(|run| run.conflicts_with(targets))
        {
            return Err(
                "Package maintenance is active or unconfirmed. Resolve it before rebooting.".into(),
            );
        }
        Ok(())
    }
}
#[tauri::command]
pub async fn preview_reboots(
    state: State<'_, Arc<Backend>>,
    targets: crate::inventory::AutomationTargets,
) -> Result<crate::reboots::Run> {
    blocking(state.inner().clone(), move |b| {
        let _dispatch = crate::release_upgrades::maintenance_lock(&b.store)?;
        let (label, hosts) = b.store.automation_snapshot(&targets)?;
        b.ensure_release_upgrade_idle(&hosts)?;
        b.ensure_packages_idle(&hosts)?;
        let expected_kernel = if let [host] = hosts.as_slice() {
            b.packages
                .latest(&b.store)?
                .filter(|run| run.kernel && !run.active)
                .and_then(|run| {
                    let result = run
                        .results
                        .into_iter()
                        .find(|result| result.host.id == host.id && result.state == "successful")?;
                    result.plan?.boot_target
                })
        } else {
            None
        };
        if expected_kernel.is_some() {
            b.reboots
                .preview_with_kernel(&b.store, &b.environment, label, hosts, expected_kernel)
        } else {
            b.reboots.preview(&b.store, &b.environment, label, hosts)
        }
    })
    .await
}
#[tauri::command]
pub async fn latest_reboots(state: State<'_, Arc<Backend>>) -> Result<Option<crate::reboots::Run>> {
    blocking(state.inner().clone(), |b| {
        b.reboots.latest_with_recovery(&b.store, &b.environment)
    })
    .await
}
#[tauri::command]
pub async fn apply_reboots(
    state: State<'_, Arc<Backend>>,
    run_id: String,
    window: Option<crate::maintenance_window::Window>,
    minimum_healthy: Option<usize>,
) -> Result<crate::reboots::Run> {
    blocking(state.inner().clone(), move |b| {
        let _dispatch = crate::release_upgrades::maintenance_lock(&b.store)?;
        if let Some(run) = b.reboots.latest(&b.store)?.filter(|run| run.id == run_id) {
            let hosts: Vec<_> = run.results.into_iter().map(|result| result.host).collect();
            b.ensure_release_upgrade_idle(&hosts)?;
            b.ensure_packages_idle(&hosts)?;
        }
        b.reboots
            .apply(&b.store, &b.environment, &run_id, window, minimum_healthy)
    })
    .await
}
#[tauri::command]
pub async fn refresh_reboots(
    state: State<'_, Arc<Backend>>,
    run_id: String,
) -> Result<crate::reboots::Run> {
    blocking(state.inner().clone(), move |b| {
        b.reboots.refresh(&b.store, &b.environment, &run_id)
    })
    .await
}
#[tauri::command]
pub async fn stop_reboots(state: State<'_, Arc<Backend>>, run_id: String) -> Result<()> {
    blocking(state.inner().clone(), move |b| {
        b.reboots.stop(&b.store, &run_id)
    })
    .await
}

#[cfg(test)]
mod maintenance_tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unresolved_maintenance_blocks_the_other_action_in_both_directions() {
        for journal in [
            "package-updates.json",
            "reboots.json",
            "release-upgrade.json",
        ] {
            for (state, active) in [("unknown", false), ("launching", false), ("running", true)] {
                let directory = tempfile::tempdir().unwrap();
                let store = Store {
                    directory: directory.path().join("data"),
                };
                let host = store
                    .save(
                        None,
                        HostInput {
                            name: "Ubuntu".into(),
                            address: "192.0.2.1".into(),
                            username: "root".into(),
                            port: 22,
                            tags: Vec::new(),
                            maintenance_note: None,
                            maintenance_exclusion: None,
                            console_url: None,
                            jump_host: None,
                            maintenance_check: None,
                            authentication: crate::inventory::Authentication::KeyFile {
                                filename: "key".into(),
                            },
                        },
                    )
                    .unwrap();
                let mut file = tempfile::NamedTempFile::new_in(&store.directory).unwrap();
                let record = if journal == "release-upgrade.json" {
                    serde_json::json!({
                        "id": uuid::Uuid::new_v4().to_string(), "host": host,
                        "current": "Ubuntu 24.04.5 LTS", "target": "26.04.1 LTS",
                        "approvedAt": 0, "state": state, "message": "",
                    })
                } else {
                    serde_json::json!({
                        "id": uuid::Uuid::new_v4().to_string(), "targetLabel":"Ubuntu", "phase":"apply", "active":active, "stopRequested":false,
                        "results":[{"host":host,"state":state,"message":"","plan":null,"digest":"","bootId":"","rebootRequired":false}]
                    })
                };
                file.write_all(&serde_json::to_vec(&record).unwrap())
                    .unwrap();
                file.persist(store.directory.join(journal)).unwrap();
                let mut same_endpoint = host.clone();
                same_endpoint.id = uuid::Uuid::new_v4().to_string();
                same_endpoint.settings.username = "ubuntu".into();
                let mut other_port = host.clone();
                other_port.settings.port = 2222;
                let mut other_endpoint = host;
                other_endpoint.settings.address = "192.0.2.2".into();
                let backend = Backend {
                    store,
                    environment: Environment {
                        home: directory.path().to_owned(),
                        agent_socket: None,
                    },
                    operations: Mutex::new(()),
                    htop: Default::default(),
                    automation: Default::default(),
                    packages: Default::default(),
                    reboots: Default::default(),
                    port_scans: Default::default(),
                    disk_queries: Default::default(),
                };
                let check = |targets: &[Host]| match journal {
                    "package-updates.json" => backend.ensure_packages_idle(targets),
                    "reboots.json" => backend.ensure_reboots_idle(targets),
                    _ => backend.ensure_release_upgrade_idle(targets),
                };
                check(&[other_endpoint.clone(), other_port]).unwrap();
                let error = check(&[other_endpoint, same_endpoint]).unwrap_err();
                assert!(error.contains("active or unconfirmed"), "{error}");
            }
        }
    }
}

#[tauri::command]
pub async fn start_port_scan(
    state: State<'_, Arc<Backend>>,
    host_id: String,
    scope: crate::port_scans::Scope,
) -> Result<crate::port_scans::Run> {
    blocking(state.inner().clone(), move |b| {
        b.port_scans.start(&b.store, &host_id, scope)
    })
    .await
}
#[tauri::command]
pub fn latest_port_scan(
    state: State<'_, Arc<Backend>>,
    host_id: String,
) -> Result<Option<crate::port_scans::Run>> {
    state.port_scans.latest(&host_id)
}

#[tauri::command]
pub fn list_port_scans(state: State<'_, Arc<Backend>>) -> Result<Vec<crate::port_scans::Run>> {
    state.port_scans.all()
}
