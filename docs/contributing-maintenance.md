# Desktop maintenance lifecycle

The Angular UI calls Tauri commands through the desktop webview. Browser-only views can render read-only examples and the desktop entry points enforce the local main window boundary. Native code owns inventory, SSH policy, remote actions, and recovery journals. Review these paths when changing maintenance behavior.

| Stage | Implementation | Verification |
| --- | --- | --- |
| IPC and inventory | [Command handlers](../apps/desktop/tower-desktop/src-tauri/src/commands.rs), [registration](../apps/desktop/tower-desktop/src-tauri/src/lib.rs), [inventory store](../apps/desktop/tower-desktop/src-tauri/src/inventory.rs) | The command handler test checks the local main window, another local window, and an external origin. Inventory tests check schema, permissions, and stable IDs. |
| Credentials and transport | [SSH preparation](../apps/desktop/tower-desktop/src-tauri/src/ssh.rs), [Ansible invocation](../apps/desktop/tower-desktop/src-tauri/src/ansible.rs) | The `tower-desktop:test-ssh` and `tower-desktop:test-ansible` Nx targets run disposable loopback fixtures. |
| Preview and approval | [Packages](../apps/desktop/tower-desktop/src-tauri/src/packages.rs), [reboots](../apps/desktop/tower-desktop/src-tauri/src/reboots.rs), [release upgrades](../apps/desktop/tower-desktop/src-tauri/src/release_upgrades.rs) | Native tests cover stale plans, concurrent controllers, canary approval, maintenance windows, and recorded dispatch. |
| Dispatch | [APT helper](../apps/desktop/tower-desktop/src-tauri/src/ubuntu_packages.py), [reboot helper](../apps/desktop/tower-desktop/src-tauri/src/ubuntu_reboot.py), [release helper](../apps/desktop/tower-desktop/src-tauri/src/ubuntu_release_upgrade.py) | Remote helpers lock by reviewed identity. Their tests exercise active and stale jobs, privilege checks, and status reconciliation. |
| Polling and recovery | [Package screen](../apps/web/tower-ui/src/app/automation/packages/packages.ts), [reboot screen](../apps/web/tower-ui/src/app/automation/reboot/reboot.ts), [release readiness](../apps/web/tower-ui/src/app/automation/upgrade-readiness.ts) | Browser tests check review transitions. The native restart tests and disposable VMs check that jobs keep their original identity across interruption. |

A preview records a proposed change and its target. When approval reaches the native layer it checks the saved host and review age, respects maintenance conflicts, and records the launch before contacting the remote helper. The remote helper retains enough state to report the outcome after the desktop is closed. An unconfirmed run can be observed through the original identifier. Resume or a new operation requires a reviewed dispatch path.

Persist only the fields needed for recovery and history. Treat remote output as untrusted text. Live logs and exported summaries have different lifetimes. The diagnostic and summary fixtures verify the persistent and exported formats.
