# Promote Admin-Tower from dev to main

The release maintainer owns the promotion decision and records the exact source
commit, CI run, installer checksum, and rollback choice in the pull request.
Use disposable Ubuntu environments for pilot acceptance.

## Review the candidate

1. Select the current commit on `dev` and open a pull request into `main`.
2. Verify that **Linux workspace checks** passed for the exact `dev` commit
   and on the pull request. The workflow runs Angular lint, unit tests and build,
   Rust tests and Clippy, and Chromium end-to-end tests.
3. Use the artifact from that commit's successful `dev` push run. Verify its
   checksum and compare the recorded source commit with the pull request head:

   ```bash
   gh run download RUN_ID --name "admin-tower-linux-amd64-DEV_SHA" --dir candidate
   cd candidate
   sha256sum --check SHA256SUMS
   test "$(cat SOURCE_COMMIT)" = DEV_SHA
   ```

   Replace `RUN_ID` and `DEV_SHA` with the run ID and full commit SHA. A new
   commit on `dev` requires a fresh run and artifact.
4. Confirm the Debian install and restart smoke passed on the candidate and
   attach any feature-specific pilot results. Record the last known-good
   installer and how to recover its app data before approving the merge.

## Promote and verify

Merge the reviewed pull request through GitHub. Verify that **Linux workspace
checks** passes on the resulting `main` commit and that the artifact's
`SOURCE_COMMIT` and manifest match that commit. Distribute the verified
`main` artifact with its checksum and release notes.

If post-merge verification fails, hold distribution. The release maintainer
chooses whether to revert via a pull request or promote a corrected candidate.
For an already distributed installer, verify that the previous installer can
read the user's current data, or restore a compatible app data backup before
reinstalling it. Use the host's own snapshot or backup procedures for any remote
OS recovery.

## Run a disposable server rehearsal

On an amd64 Linux machine with KVM, install QEMU, genisoimage, OpenSSH and
util-linux. Download the Ubuntu Server cloud image and verify its checksum
against Canonical's signed manifest. Keep the image on a filesystem with
space for the guest overlay.

```bash
bash apps/desktop/tower-desktop/tests/with-ubuntu-vm.sh /path/to/verified.img -- bash -c '
  ssh -F /dev/null -o BatchMode=yes -o StrictHostKeyChecking=yes \
    -o "UserKnownHostsFile=$ADMIN_TOWER_VM_KNOWN_HOSTS" \
    -i "$ADMIN_TOWER_VM_KEY" -p "$ADMIN_TOWER_VM_SSH_PORT" ubuntu@127.0.0.1 lsb_release -ds
'
```

The helper starts a new loopback-only guest with isolated SSH keys and
removes the guest overlay and keys on exit. It prints the evidence directory
containing the guest console and test output. Set `ADMIN_TOWER_VM_SSH_PORT`
to a free loopback port if the default of 42229 is occupied. Set
`ADMIN_TOWER_VM_WORK_ROOT` and `ADMIN_TOWER_VM_EVIDENCE_ROOT` to existing
directories to choose the locations for the overlay and evidence.

To rehearse the full installed-desktop upgrade from Ubuntu 24.04 LTS to
26.04 LTS, first verify the Debian artifact and use a verified 24.04
cloud image. The test controller also needs Docker. The graphical app
runs in a disposable Ubuntu container and the managed server is a separate
KVM guest. Ensure the loopback SSH port and WebKit automation port 4444
are free before running:

```bash
bash apps/desktop/tower-desktop/tests/rehearse-installed-upgrade.sh \
  /path/to/verified-noble-server.img /path/to/Admin-Tower_0.0.0_amd64.deb
```

The test reopens the app during installation, checks that the journal keeps
the same run ID, and verifies the guest release, SSH socket, and configured
network service after reboot. The evidence directory retains the desktop
test output and guest console.

To check app data compatibility across Debian package builds, mount the
previous and candidate installers in a disposable Ubuntu 26.04 amd64
container. Run `tests/smoke-desktop-package-upgrade.sh` from the desktop
project as root inside the container with the previous and candidate
package paths. It verifies the installed candidate executable and checks
that the host, group, and unresolved journal identities and stored bytes
match across package replacement.
