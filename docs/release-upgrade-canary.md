# Ubuntu release-upgrade canary pilot

Run this pilot on disposable Ubuntu Server VMs. The existing release-upgrade action processes one host. The fleet decision requires a separate approval after reviewing the canary evidence.

## Nominate the canary

- Select one VM for each supported source release, target release, boot mode, storage layout, and workload profile being considered. Run each canary independently.
- Record the expected Ubuntu release, boot mode, SSH startup unit, critical systemd services, and any application health check. Include examples of package holds, third-party repositories, or other configuration that the cohort actually uses.
- Verify the VM's SSH host key and recovery-console access. Take a checkpoint, verify that it can be restored, and record its ID. Assign an operator to monitor and a reviewer to approve recovery or further dispatch.

## Run and record the upgrade

1. Install the exact approved desktop artifact. Record its source commit, CI run, and installer checksum.
2. Select the canary only. Review its identity, offered Ubuntu release, package state, free space, and baseline service health. Record the review and the approval that starts the installer.
3. Monitor the run through the first verified post-upgrade SSH connection. Capture the run ID, source and target releases, boot ID change, systemd state, SSH startup unit, and critical service or application check results.
4. Exercise recovery on a fresh canary of the same profile. Restore the checkpoint after the installer starts, then verify the expected source release, working SSH, service health, and reconciliation of the original run ID.

The installed app and QEMU rehearsal are described in [the release runbook](releasing.md#run-a-disposable-server-rehearsal).

## Stop conditions and approval

Stop the pilot if the reviewed release or host identity changes, the preflight fails, the installer outcome is unconfirmed, SSH or the recovery console is lost, the system is degraded, or a required service or application check fails. Preserve console and run evidence. Reconcile the original run before considering a retry. If recovery is required, restore the reviewed checkpoint and repeat the source-release, SSH, and service checks.

Before approving another cohort, the reviewer records which profile passed, its upgrade and recovery run IDs, verification results, and any deviations. Approve only the next explicitly reviewed targets. A failure or an unconfirmed outcome pauses further approvals. If an environment differs in boot, storage, release path, or critical services, rehearse a disposable representative of that profile first.
