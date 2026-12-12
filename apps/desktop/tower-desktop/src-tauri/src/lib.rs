#[cfg(target_os = "linux")]
mod admin;
#[cfg(target_os = "linux")]
mod automation;
#[cfg(target_os = "linux")]
mod commands;
#[cfg(target_os = "linux")]
mod diagnostics;
#[cfg(target_os = "linux")]
mod htop;
#[cfg(target_os = "linux")]
mod facts;
mod inventory;
#[cfg(target_os = "linux")]
mod packages;
#[cfg(target_os = "linux")]
mod reboots;
#[cfg(target_os = "linux")]
mod ansible;
#[cfg(target_os = "linux")]
mod maintenance_health;
#[cfg(target_os = "linux")]
mod maintenance_history;
#[cfg(all(test, target_os = "linux"))]
mod ipc_compatibility;
#[cfg(target_os = "linux")]
mod maintenance_state;
#[cfg(target_os = "linux")]
mod maintenance_window;
mod run_records;
#[cfg(target_os = "linux")]
mod port_scans;
#[cfg(target_os = "linux")]
mod upgrade_readiness;
#[cfg(target_os = "linux")]
mod release_upgrades;
#[cfg(target_os = "linux")]
mod ssh;

/// Return before initializing the webview when launched by a terminal adapter.
pub fn run_ssh_session() -> Option<i32> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|arg| arg == "--ssh-session") {
        #[cfg(target_os = "linux")]
        return Some(ssh::session_helper(&args));
        #[cfg(not(target_os = "linux"))]
        return Some(1);
    }
    if args.get(1).is_some_and(|arg| arg == "--admin-session") {
        #[cfg(target_os = "linux")]
        return Some(admin::session_helper(&args));
        #[cfg(not(target_os = "linux"))]
        return Some(1);
    }
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "linux")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::list_host_groups,
        commands::save_host_group,
        commands::delete_host_group,
        commands::ansible_availability,
        commands::list_port_scans,
        commands::start_port_scan,
        commands::latest_port_scan,
        commands::start_quick_ping,
        commands::latest_quick_ping,
        commands::start_ping,
        commands::latest_ping,
        commands::cancel_ping,
        commands::check_upgrade_readiness,
        commands::start_release_upgrade,
        commands::latest_release_upgrade,
        commands::refresh_release_upgrade,
        commands::recover_release_upgrade,
        commands::maintenance_history,
        commands::search_maintenance_history,
        commands::notify_maintenance,
        commands::observe_release_upgrade,
        commands::preview_packages,
        commands::latest_packages,
        commands::apply_packages,
        commands::refresh_packages,
        commands::stop_packages,
        commands::pause_packages,
        commands::preview_reboots,
        commands::latest_reboots,
        commands::apply_reboots,
        commands::refresh_reboots,
        commands::stop_reboots,
        commands::start_htop,
        commands::poll_htop,
        commands::input_htop,
        commands::resize_htop,
        commands::stop_htop,
        commands::list_hosts,
        commands::import_inventory_hosts,
        commands::export_inventory_metadata,
        commands::backup_inventory,
        commands::restore_inventory,
        commands::save_host,
        commands::host_trust,
        commands::edit_inventory_tag,
        commands::delete_host,
        commands::list_identities,
        commands::list_terminals,
        commands::connect_host,
        commands::host_system_info,
        commands::host_system_batch,
        commands::inspect_host,
        commands::service_journal,
        commands::host_evidence,
        commands::disk_usage,
        commands::cancel_disk_usage,
        commands::review_host_action,
        commands::start_host_action,
        commands::get_host_operation,
    ]);
    builder
        .setup(|app| {
            #[cfg(target_os = "linux")]
            {
                use tauri::Manager;
                let directory = app.path().app_data_dir()?;
                // WebKit can create this directory before the first inventory read.
                // Initialize it first while retaining the inventory's permission checks.
                if matches!(std::fs::symlink_metadata(&directory),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound)
                {
                    if let Err(error) = inventory::private_dir(&directory) {
                        log::warn!("Could not initialize private inventory directory: {error}");
                    }
                }
                let backend = std::sync::Arc::new(commands::Backend {
                    store: inventory::Store { directory },
                    environment: ssh::Environment::current().map_err(std::io::Error::other)?,
                    operations: std::sync::Mutex::new(()),
                    htop: Default::default(),
                    automation: Default::default(),
                    packages: Default::default(),
                    reboots: Default::default(),
                    port_scans: Default::default(),
                    disk_queries: Default::default(),
                });
                if let Err(error) = backend.port_scans.startup(backend.store.directory.clone()) {
                    log::warn!("Automatic port scans could not start: {error}");
                }
                // The runner spawns its worker immediately; SSH never blocks app setup.
                if let Err(error) = backend
                    .automation
                    .startup(&backend.store, &backend.environment)
                {
                    log::warn!("Startup connectivity check could not start: {error}");
                }
                app.manage(backend);
            }
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            for window in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app, window)?.build()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            #[cfg(target_os = "linux")]
            if matches!(event, tauri::RunEvent::Exit) {
                use tauri::Manager;
                app.state::<std::sync::Arc<commands::Backend>>()
                    .port_scans
                    .shutdown();
                app.state::<std::sync::Arc<commands::Backend>>()
                    .reboots
                    .shutdown();
                app.state::<std::sync::Arc<commands::Backend>>()
                    .packages
                    .shutdown();
                app.state::<std::sync::Arc<commands::Backend>>()
                    .automation
                    .shutdown();
                app.state::<std::sync::Arc<commands::Backend>>()
                    .htop
                    .stop_all();
            }
        });
}
