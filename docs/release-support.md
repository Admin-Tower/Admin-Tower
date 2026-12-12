# Admin-Tower 0.1.0 support contract

Use this contract to decide whether to promote the first supported Linux
desktop release. The evidence below establishes the starting point. Record
fresh acceptance results for the exact release candidate before publication.

## Desktop controller

| Platform | Verified baseline | Required candidate evidence |
|---|---|---|
| Ubuntu 26.04, amd64 | Signed Debian package installed and relaunched in CI. The installed desktop also checked Ansible and passed Quick Ping against a disposable Ubuntu 24.04 host. | Install, launch, remove, recover an existing pilot profile, and exercise the packaged inventory and maintenance reviews. |
| Ubuntu 26.04, arm64 | Native signed Debian package installed and relaunched in a matching Ubuntu container. | Repeat the install and removal lifecycle and verify strict SSH and Ansible from the installed controller before advertising automation on this architecture. |

The browser build provides a preview of the interface. Use the installed
Linux desktop for SSH and Ansible. See the [toolchain and prerequisites](supported-toolchain.md)
and [operator guide](operator-guide.md). The baseline for both installers is
[workspace validation for `9583901`](https://github.com/Admin-Tower/Admin-Tower/actions/runs/48902722021).

## Managed hosts

| Host profile | Evidence and 0.1.0 scope |
|---|---|
| Ubuntu 24.04 LTS amd64 | Primary acceptance target for inventory, Quick Ping, reviewed APT maintenance, reboot, and single-host kernel maintenance. The kernel fixture verified a new boot, an earlier GRUB entry, and checkpoint restoration. |
| Ubuntu 24.04 → 26.04 LTS amd64 | Single-host release upgrade and restored-host reconciliation passed in the installed pilot. Review the Ubuntu-offered target and verify SSH access, a checkpoint, and a recovery console on a disposable representative of the profile before dispatch. |
| Debian 12 amd64 | Strict SSH inventory and read-only inspection plus APT preview passed. Apply and reboot acceptance is tracked in AT-172. |
| Debian 13 amd64 | Inspection and APT preview passed. A reviewed fixture package apply and a separate verified reboot passed on Debian 13.8. |
| Fedora and RHEL | Fedora has read-only fixture evidence. RHEL has a container userspace probe. Additional operations require the evidence tracked in M18. |

Treat each capability as scoped to its recorded distro, architecture,
privileges, and boot configuration. See the [Linux matrix](linux-matrix.md),
[kernel recovery rehearsal](kernel-maintenance.md), and
[release-upgrade canary](release-upgrade-canary.md) for fixture details.

## Release decision

- Run repository validation and verify that the displayed version, tag, and
  both Debian package versions match `0.1.0`.
- Check the exact candidate's installer lifecycle and documented workflows.
  Record migration and rollback results with the candidate commit and package
  checksums. Rehearse maintenance and recovery on disposable guests.
- Stage both installers, SHA-256 manifests, and exact source references in a
  draft. Verify signed provenance and download the draft assets for review.
- Record limitations and rollback instructions in the release notes. The
  maintainer approves publishing after AT-101 through AT-109 pass. Verify the
  published downloads again and keep the acceptance links with the release.

See the [ranked roadmap](../ROADMAP-NEXT.md#m11--supported-linux-desktop-release--p0)
and the [promotion and recovery procedure](releasing.md).
