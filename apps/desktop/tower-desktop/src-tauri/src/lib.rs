// Use the production command set for the ACL audit as well as dispatch.
#[cfg(target_os = "linux")]
macro_rules! desktop_commands {
    ($mode:ident) => { desktop_commands!(@$mode;
        list_host_groups,
        save_host_group,
        delete_host_group,
        ansible_availability,
        list_port_scans,
        start_port_scan,
        latest_port_scan,
        start_quick_ping,
        latest_quick_ping,
        start_ping,
        latest_ping,
        cancel_ping,
        check_upgrade_readiness,
        start_release_upgrade,
        latest_release_upgrade,
        refresh_release_upgrade,
        recover_release_upgrade,
        maintenance_history,
        search_maintenance_history,
        notify_maintenance,
        observe_release_upgrade,
        preview_packages,
        latest_packages,
        apply_packages,
        refresh_packages,
        stop_packages,
        pause_packages,
        preview_reboots,
        latest_reboots,
        apply_reboots,
        refresh_reboots,
        stop_reboots,
        start_htop,
        poll_htop,
        input_htop,
        resize_htop,
        stop_htop,
        list_hosts,
        import_inventory_hosts,
        export_inventory_metadata,
        backup_inventory,
        restore_inventory,
        save_host,
        host_trust,
        open_recovery_console,
        edit_inventory_tag,
        delete_host,
        list_identities,
        list_terminals,
        connect_host,
        host_system_info,
        host_system_batch,
        inspect_host,
        service_journal,
        host_evidence,
        disk_usage,
        cancel_disk_usage,
        review_host_action,
        start_host_action,
        get_host_operation
    ) };
    (@names; $($name:ident),*) => { [$(stringify!($name)),*] };
    (@handler; $($name:ident),*) => { tauri::generate_handler![$(commands::$name),*] };
}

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
    let builder = builder.invoke_handler(desktop_commands!(handler));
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
