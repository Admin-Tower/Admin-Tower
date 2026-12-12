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
| Fedora Cloud Base 45 amd64, build 45-1.4 | Native SSH inventory and administration snapshots passed for OS, accounts, groups, services and storage. Write actions stayed disabled. | DNF and reboot passed in the separate disposable rehearsal below. Account and service changes remain unverified. |
| Red Hat UBI 9.9 amd64, image digest `sha256:b53a088876cc7b894a4facb45f9e9833bd13f33c017208932ad24d263314c7b9` | The inventory collector read the OS and filesystem data. The hostname tool is absent and systemd service evidence is unavailable in this container. | A full RHEL VM is needed for SSH, host kernel, systemd, storage, and SELinux acceptance. |

Fedora was verified against its signed [cloud image manifest](https://fedoraproject.org/cloud/download/). Reuse the Debian inspection command with `ADMIN_TOWER_VM_SSH_USER=fedora` and `ADMIN_TOWER_EXPECT_DISTRO=fedora` on the verified Fedora image. The Red Hat userspace probe used the vendor's [Universal Base Image](https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/9/html-single/building_running_and_managing_containers/index) without network access.

## Disposable Debian release and recovery rehearsal

Use only a checksum-verified Bookworm generic amd64 cloud image. The test
requires KVM, a private QMP socket, Ansible, and access to Debian mirrors.
It uses the ephemeral VM credentials created by the wrapper. Keep the
evidence directory private. Never run the playbook against inventory.

```bash
ADMIN_TOWER_VM_SNAPSHOT=1 ADMIN_TOWER_VM_SSH_USER=debian \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified-bookworm.qcow2 -- \
  bash apps/desktop/tower-desktop/tests/rehearse-debian-release.sh
```

In a second terminal, set `out` to the new `admin-tower-vm-*` directory.
Follow `$out/test.log`. The rehearsal enables a loopback HTTP service with
a unique response, saves the guest checkpoint and refreshes the disposable
fixture using Debian main without backports. It finishes Bookworm maintenance
before simulating the minimal and full Trixie upgrades. The release step waits
up to 15 minutes. Review the sources, versions, additions, replacements and
removals in `$out/plan`. Check the run ID and digest against the review line.
Only after accepting that exact plan, write its reviewed values.

```bash
printf '%s %s\n' "$reviewed_run_id" "$reviewed_sha256" > "$out/approve"
```

Ansible repeats the simulation and checks the approval before installing.
After reboot, it checks Debian 13, the boot and machine identities, the package
database, pinned SSH and the HTTP response. The controller then restores the
checkpoint and compares the run ID, original Debian 12 release, machine ID,
boot ID, kernel, dpkg status digest and workload. The wrapper discards the
guest on exit. This rehearsal does not enable desktop release execution.

Run `1261e6e8-d0aa-431b-ba95-3ffacf8d1df7` passed on the verified
Bookworm image. After approval, the guest booted Debian 13 with kernel
`6.12.121+deb13-amd64`. SSH and the run-specific HTTP response passed.
Restoring the checkpoint recovered Debian 12 with `6.1.0-58-amd64` and
the original identity, package digest, SSH access and workload response.

## Fedora 45 DNF and reboot rehearsal

Use the verified Fedora 45 Generic cloud image and a trusted GnuPG keyring
containing the Fedora 45 public key. Verify the signed image manifest with
`gpgv` and check its matching SHA256 before booting. The fixture imports the
same pinned public key into the ephemeral guest. The current controller
uses Ansible raw commands because its regular module bootstrap failed on
the guest Python runtime.

```bash
ADMIN_TOWER_FEDORA_KEYRING=/absolute/path/to/fedora.gpg \
ADMIN_TOWER_VM_WORKLOAD=auditd.service ADMIN_TOWER_VM_SSH_USER=fedora \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified-fedora.qcow2 -- \
  bash apps/desktop/tower-desktop/tests/rehearse-fedora-maintenance.sh
```

Check the proposed versions, replacements and sizes in the new evidence
directory's `test.log` and inspect `plan` for the stored DNF transaction,
boot ID, configured service, installed package digest and staged file hashes.
During the 15-minute review window, write the SHA256 of the approved plan
to `approve` in that directory. The test checks the digest again, verifies
RPM signatures, replays the stored transaction with external repos disabled,
checks installed versions and reboots. Acceptance requires a new boot,
strict SSH, running systemd, the configured service and the reviewed versions.
The test grants no Fedora write capability in the desktop.

Fedora 45 build 45-1.4 passed. The DNF review showed four replacements
and no additional installs or removals. Each RPM signature and payload
digest passed. The installed versions of `audit`, `audit-libs`, `audit-rules`
and `python3-audit` moved from `4.2.1-2.fc45` to `4.2.2-2.fc45` on x86_64.
The boot ID changed from `515ffffa-7fe3-4da4-a254-1e86aaac0722` to
`d27004d0-f768-46c3-b132-0a7edaecf17b`. Strict SSH returned, systemd
reported `running`, and the configured `auditd.service` was active.

## Full RHEL inspection gate

Supply an authorized RHEL KVM cloud image verified against its vendor
checksum. The image must support cloud-init with the NoCloud seed. Set
the login to the image's documented cloud user.

```bash
ADMIN_TOWER_VM_SSH_USER=cloud-user ADMIN_TOWER_EXPECT_DISTRO=rhel NX_DAEMON=false \
  bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified-rhel.qcow2 -- \
  pnpm nx run tower-desktop:test-linux-inspection --excludeTaskDependencies
```

The native fixture requires pinned SSH, the guest kernel, active sshd
under systemd, failed-service evidence, mounted root and disk observations,
and an explicit SELinux mode. Missing or unknown SELinux status fails the
gate. Write capabilities must remain disabled. Full RHEL acceptance is pending.

## ARM64 managed host

Use Debian 12 generic arm64 with its official SHA512 manifest. Install
QEMU system emulation for aarch64, qemu-img, genisoimage, sfdisk, debugfs,
OpenSSH, Ansible and the workspace toolchain on the controller. Run from
the repository root with space for two temporary sparse disk copies.

```bash
bash apps/desktop/tower-desktop/tests/inspect-debian-arm64.sh \
  /path/to/debian-12-generic-arm64.qcow2 /path/to/SHA512SUMS
```

The wrapper validates the image, extracts its matching kernel and initramfs
without mounting a disk and boots an isolated overlay under QEMU TCG.
It checks the reported aarch64 kernel, collects the native host snapshot
and runs an APT review. Package apply is explicitly unset. Both Nx targets
disable result caching. This tests an emulated managed host. Native arm64
desktop packaging has separate CI evidence.

The verified generic Bookworm guest reported Linux `6.1.0-58-arm64`
on aarch64. Both uncached Nx targets passed with pinned SSH. The Ansible
preview reported one eligible update and zero deferred packages. No package
was applied. The fixture uses direct kernel boot and does not qualify UEFI.

## Selecting disposable checks

After the [VM preflight](development-fixtures.md), place the two Debian
amd64 images named above and their independently trusted vendor manifests
in an isolated directory. Name the manifests bookworm-SHA512SUMS and
trixie-SHA512SUMS. Only selected images and manifests are required.

```bash
bash apps/desktop/tower-desktop/tests/vm-matrix.sh /path/to/images \
  bookworm-inspect trixie-inspect bookworm-preview trixie-preview
```

Each row verifies the exact filename and SHA512 before starting a fresh
overlay with independent client and host keys. The checks run sequentially
and stop on failure. Preview refreshes disposable APT indexes and never
approves installation. Keep the printed evidence directories private.
