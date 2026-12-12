# Admin-Tower operator guide

## Install and connect

Use the native Debian installer matching your workstation architecture.
[Verify the installer](releasing.md#linux-installer-architecture-and-provenance),
then install the downloaded package with `sudo apt install ./PACKAGE.deb` and
launch Admin-Tower as your normal desktop user. The
[first-host guide](first-host.md) walks through SSH trust, local identities,
Ansible availability and a verified Ping. Keep remote keys and console access
available during maintenance.

## Plan and carry out maintenance

- **Packages.** Select hosts and open **Automation → Package updates**. Review
  eligible packages, failures and deferred updates. Preview refreshes indexes
  and reports changes. Apply uses the reviewed versions. Handle failed APT
  signatures at the named repository and run a new preview afterward.
- **Reboots.** Review the SSH startup check and workload downtime. Use the
  reviewed automation task for a rollout. The inventory row **Reboot** starts a
  single-host reboot after preflight. The task verifies a new boot and checks
  SSH and application health where configured.
- **Kernel.** Follow the [kernel maintenance runbook](kernel-maintenance.md)
  to review a kernel, install it, verify the expected boot and rehearse fallback.
- **Release upgrades.** Start with [release upgrade readiness and the canary
  procedure](release-upgrade-canary.md) on a disposable Ubuntu guest. Verify
  the recovery console and checkpoint before approval.
- **Reporting.** Use **Search** or Ctrl+K to find a host, group, task or recorded
  run. Use [the filtered health report](inventory-transfer.md#filtered-health-report)
  to export cached observations for a handover.

Enable **Maintenance notifications** in the sidebar to receive status updates
while the desktop app is running. On Ubuntu or Debian the `libnotify-bin`
package provides `notify-send`. The desktop notification service must support
actions for **Open run** to bring the app forward and open the result.

A package fixture example is the [Debian rehearsal](linux-matrix.md).
For Ubuntu 24.04 → 26.04, the
[pilot prerelease](https://github.com/Admin-Tower/Admin-Tower/releases/tag/v0.0.0-pilot.1)
records the installed desktop upgrade and recovery test on disposable guests.

## Diagnose and recover

When an operation loses contact with the host, open **Automation →
Maintenance inbox** and inspect the operation's current status. Use its
refresh control to check the original run ID. If SSH trust fails, verify the
server key through its console or administrator before changing your trust file.
Review privilege failures against the
[maintenance account permissions](maintenance-privileges.md).

If a guest needs checkpoint recovery, restore it using your provider or
hypervisor console. For a release upgrade, return to its existing run and use
**Verify restored host**. For a failed kernel boot, use the
[GRUB fallback and checkpoint steps](kernel-maintenance.md). Retain the
run ID and record the independently observed release, kernel, SSH connection
and service health before reopening the maintenance window.

## Share selected health findings

On the host page, open **Host health handover** and select the observations
to share. Review the values, UTC timestamps and excluded count before
downloading JSON. System selections keep the displayed sample across refreshes.
Rerunning an extra check clears that check's selections. Changing the host or
connection clears the handover. Host settings and raw logs are excluded.
Check for identifying device, repository and workload names before sharing.

System checks can include APT source status, clock skew and the configured
HTTPS service certificate. A missing APT success stamp leaves freshness
unknown. Clock uncertainty includes the Ansible round trip. Storage can
show drive health when the tools and permissions allow it. Processes shows
only workloads visible to the selected runtime account. Missing evidence
does not establish that a service or disk is healthy.
