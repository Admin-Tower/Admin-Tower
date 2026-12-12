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

### Debian 12 Bookworm, amd64

The checksum-verified cloud guest exposed a missing APT download directory.
After the worker fix, a fresh guest verified both reviewed packages through
the native Ansible maintenance flow. The installed versions matched the plan.

| Package | Before | Verified after |
| --- | --- | --- |
| admin-tower-rehearsal:amd64 | 1.0 | 2.0 |
| python3-oauthlib:amd64 | 3.2.2-1 | 3.2.2-1+deb12u1 |

A separately reviewed reboot changed the boot ID from
`d4951995-c9f5-4b45-80a5-9a04a2bf1465` to
`9a46d348-fa38-447d-8364-baef35d32b2b`. Strict SSH returned using the
original pinned host key. To reproduce, use the Bookworm image in the
command above. Additional eligible versions depend on repository state.

### Debian 12 release readiness

Run the Bookworm inspection command above with
`tower-desktop:test-debian-readiness` on the same verified cloud image.
The disposable fixture checks free space, flags the image's enabled
`bookworm-backports` suite for review, and compares an active SSH service
with an absent workload. The automated fixtures also cover a full disk and
mixed release suites. Assessment uses cached APT metadata. Debian 13 is a
planning target only. The desktop blocks execution even if all checks pass.

## Fedora and RHEL inspection evaluation

| Fixture | Observed | Remaining evidence |
| --- | --- | --- |
| Fedora Cloud Base 45 amd64, build 45-1.4 | Native SSH inventory and administration snapshots passed for OS, accounts, groups, services and storage. Write actions stayed disabled. | No package, account, service, or reboot writes were evaluated. |
| Red Hat UBI 9.9 amd64, image digest `sha256:b53a088876cc7b894a4facb45f9e9833bd13f33c017208932ad24d263314c7b9` | The inventory collector read the OS and filesystem data. The hostname tool is absent and systemd service evidence is unavailable in this container. | A full RHEL VM is needed for SSH, host kernel, systemd, storage, and SELinux acceptance. |

Fedora was verified against its signed [cloud image manifest](https://fedoraproject.org/cloud/download/). Reuse the Debian inspection command with `ADMIN_TOWER_VM_SSH_USER=fedora` and `ADMIN_TOWER_EXPECT_DISTRO=fedora` on the verified Fedora image. The Red Hat userspace probe used the vendor's [Universal Base Image](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/9/html-single/building_running_and_managing_containers/index) without network access.
