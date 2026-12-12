# Promote Admin-Tower from dev to main

The release maintainer owns the promotion decision and records the exact source
commit, CI run, installer checksum, and rollback choice in the pull request.
Use disposable Ubuntu environments for pilot acceptance. The [0.1.0 support contract](release-support.md)
records the host and controller matrix and the candidate acceptance criteria.

## Required checks on main

Open a promotion pull request from `dev` into `main`. GitHub Actions must
report success for **Linux workspace checks (amd64)** and **Linux workspace
checks (arm64)** on the pull request. Update the branch and rerun checks if
`main` changes after review. The release maintainer merges the pull request
after reviewing the exact candidate and its evidence. Installer provenance
is a separate push-run check and is required before distribution.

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
cloud image. The test controller also needs Docker and OVMF for the UEFI
guest. The graphical app runs in a disposable Ubuntu container and the managed
server is a separate KVM guest. Ensure the loopback SSH port and WebKit automation port 4444
are free before running. Set `ADMIN_TOWER_WEBDRIVER_PORT` to use another
loopback automation port.

```bash
bash apps/desktop/tower-desktop/tests/rehearse-installed-upgrade.sh \
  /path/to/verified-noble-server.img /path/to/Admin-Tower_0.0.0_amd64.deb
```

The test reopens the app during installation, checks that the journal keeps
the same run ID, and verifies the guest release, SSH socket, and configured
network service after reboot. The evidence directory retains the desktop
test output and guest console. If the desktop rejects the upgraded guest,
the test also records failed systemd units and the GRUB boot service journal
when SSH is available.

Run the same command with `restore` after the package path to test recovery.
It checkpoints the disposable 24.04 guest before approval, restores the
checkpoint after the real installer starts, and uses the installed app to
verify that the restored host closes the original upgrade run. The controller
uses the local QEMU monitor for the checkpoint. The app talks to the guest
over SSH.

To check app data compatibility across Debian package builds, mount the
previous and candidate installers in a disposable Ubuntu 26.04 amd64
container. Run `tests/smoke-desktop-package-upgrade.sh` from the desktop
project as root inside the container with the previous and candidate
package paths. It verifies the installed candidate executable and checks
that the host, group, and unresolved journal identities and stored bytes
match across package replacement. The same rehearsal then reinstalls the previous
package, preserves the candidate profile, restores the pre-upgrade backup,
and verifies that the previous app can open the restored profile and journal.
Run the rehearsal only in a disposable Ubuntu desktop environment.

## Disposable-VM pilot checklist

Use the [release-upgrade canary pilot](release-upgrade-canary.md) when
evaluating a rollout profile before broader approval.

- Download the installer and SHA-256 manifest linked from the pilot release.
  Run `sha256sum --check SHA256SUMS` in the download directory and match the
  source commit in the release notes to the build record.
- Install the package on a disposable Ubuntu desktop and open the app with a
  fresh profile.
- Boot a disposable Ubuntu 24.04 LTS server with a recovery console, a known
  SSH host key, a verified pre-upgrade checkpoint, and a service health check.
- Complete the installed-app upgrade rehearsal. Record the original and new
  release, the run ID, the first verified SSH response after reboot, and the
  configured service check.
- Repeat on a fresh disposable guest in recovery mode. Record the interruption,
  checkpoint restoration, and confirmation that the original run ID closes.
- Attach both rehearsal results to the pilot release. Keep the release marked
  as a prerelease while pilot testing is limited to disposable VMs.

The desktop keeps up to 4 KiB of release upgrade progress in its private
journal. It records fixed event descriptions such as downloading,
configuring, and rebooting. The live view displays the remote installer output
while the desktop can reach the guest.

## Stage a release draft

After promotion, run **Stage Linux release draft** on `main` and provide the
successful **Workspace validation** push run ID for the current `main` commit.
The workflow verifies both package checksums, provenance, architecture and
version before attaching both packages, their CycloneDX reports, the checksum manifest, and
source commit to a draft. Review that draft and add the release notes before
publishing. A duplicate release tag stops draft creation.

## Linux installer architecture and provenance

The workspace workflow builds native Debian installers for amd64 and arm64.
Download the artifact for your architecture from a successful workflow run.
Each build checks the Debian architecture field and runs the installer under
Xvfb in a matching Ubuntu container. The Chromium suite runs on amd64.
See the [GitHub-hosted runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

The signing job publishes Sigstore build provenance for each installer.
Verify the downloaded package before running the installer. Use the expected
source commit and source ref for the release or pilot you selected.

```bash
sha256sum --check SHA256SUMS
gh attestation verify ./admin-tower_0.0.0_amd64.deb \
  --repo Admin-Tower/Admin-Tower \
  --signer-workflow Admin-Tower/Admin-Tower/.github/workflows/validate.yml \
  --source-digest EXPECTED_SOURCE_COMMIT --source-ref refs/heads/dev
```

Substitute the downloaded filename and the source commit from the associated
GitHub release or workflow run. The workflow verifies each original installer
and requires verification to fail for a copy with changed bytes. The earlier
pilot predates this signing workflow. See [GitHub's artifact attestation guide](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).

## Removing the desktop package

Close the app and run `sudo apt-get remove admin-tower`. This removes the
desktop binary and leaves each user's private profile under
`${XDG_DATA_HOME:-$HOME/.local/share}/io.github.admintower.desktop`.
Keep it for reinstallation and recovery. Removing the app does not cancel
remote maintenance. Reconcile unresolved runs before retiring the profile.
The installer smoke test checks journal bytes, ownership and permissions
after removal on both supported architectures.

### Installer software bill of materials

Each architecture includes a CycloneDX 1.6 JSON file beside the Debian installer.
Its component list covers the native Cargo normal dependency graph and installed
JavaScript production dependencies. It can include libraries removed by bundling.
It excludes build-only dependencies and operating system packages supplied by
the target machine. The subject records the architecture, version, SHA256 of
the exact installer, and source commit.

From a checkout of the reviewed commit, verify both files with the provenance
command above using each filename in turn, then verify their pairing.

```sh
python3 .github/scripts/installer-sbom.py /path/to/Admin-Tower_0.1.0_amd64.deb "$(git rev-parse HEAD)" --verify
```

The draft workflow repeats these checks for both architectures before attaching
the two inventories to the release. A valid checksum alone cannot establish
the origin of the bill of materials.

## Offline installer verification

On a connected trusted workstation, fetch the exact Debian installer and
record its reviewed full source commit independently. With the GitHub CLI,
prepare the provenance and trusted roots in a clean directory.

```bash
gh attestation download "$package" --repo Admin-Tower/Admin-Tower
gh attestation trusted-root > trusted_root.jsonl
```

Transfer the package and its sha256-prefixed JSONL bundle to the offline
machine. Deliver the trusted root and verifier through a separately trusted
channel. Confirm the full commit against the approved release record. Use
the exact bundle filename emitted by the download command.

```bash
bash .github/scripts/offline-installer.sh "$package" "$bundle" trusted_root.jsonl "$commit" refs/heads/main
```

The check requires both successful verification and rejection of an altered
temporary copy. Development rehearsals use refs/heads/dev. Refresh the
trusted root from a trusted connected workstation for each release.
