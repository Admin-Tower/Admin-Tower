# Linux host verification matrix

The host administration snapshot was exercised over strict OpenSSH against disposable amd64 KVM cloud images. The fixture checks the OS and inventory snapshot, user and group enumeration, systemd services, and mounted filesystems. It leaves the host’s configuration untouched.

| Guest | Image | Read-only inspection |
| --- | --- | --- |
| Debian 12 Bookworm | `debian-12-generic-amd64.qcow2` | Passed |
| Debian 13 Trixie (13.8) | `debian-13-generic-amd64.qcow2` | Passed |

Use the [official Debian cloud images](https://www.debian.org/distrib/) and verify the image checksum against its build manifest. For each image, run from the workspace:

```bash
ADMIN_TOWER_VM_SSH_USER=debian ADMIN_TOWER_EXPECT_DISTRO=debian NX_DAEMON=false \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified.qcow2 -- \
  pnpm nx run tower-desktop:test-linux-inspection --excludeTaskDependencies
```

The fixture retains the guest console and test log in the generated evidence directory. Each row describes the tested inspection surface. Ubuntu release upgrades use the [separate disposable-VM rehearsal](releasing.md#run-a-disposable-server-rehearsal).

## Package maintenance

Native APT preview passed on both Debian images. On a separate Debian 13.8 VM, the rehearsal installed an inert package at version 1.0, previewed version 2.0, approved the exact update, and verified the installed version. A separate reboot review verified a changed boot ID and SSH connectivity. The test-only local APT source exists inside the disposable VM. Normal package execution requires trusted candidates and retains strict repository signature checks.

```bash
ADMIN_TOWER_VM_SSH_USER=debian ADMIN_TOWER_EXPECT_DISTRO=debian NX_DAEMON=false \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified-trixie.qcow2 -- \
  bash apps/desktop/tower-desktop/tests/rehearse-debian-maintenance.sh
```
