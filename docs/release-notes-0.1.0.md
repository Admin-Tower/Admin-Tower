## Admin-Tower 0.1.0 for Linux

The installed desktop manages inventories, runs Ansible Quick Ping and
previews APT changes. Package installation, reboot, kernel maintenance and
release upgrades are separate actions. Check the target and recovery plan
before confirming a change. Quick Reboot dispatches with one click.

### Scope and limits

- Install on Ubuntu 26.04 using the Debian package for your architecture.
  The browser preview cannot run SSH or Ansible. Treat arm64 automation
  as unverified until the installed controller passes its SSH rehearsal.
- Ubuntu 24.04 amd64 is the primary managed guest. Debian 12 support covers
  inspection and APT preview. Fedora and RHEL maintenance is outside this
  release's support scope.
- A disconnected run can remain unresolved. Reopen its review and check
  the host before taking further action. Never retry an uncertain dispatch
  solely because the desktop closed.

### Verify both installers and their software inventories

In an empty directory, use GitHub CLI and jq to compare against the independently
reviewed main commit shown above. Stop on any failure.

```bash
set -eu
expected=REVIEWED_MAIN_SHA
repo=Admin-Tower/Admin-Tower
gh release download v0.1.0 --repo "$repo" -p '*.deb' -p '*.cdx.json' -p SHA256SUMS -p SOURCE_COMMIT
test "$(cat SOURCE_COMMIT)" = "$expected"
sha256sum --check SHA256SUMS
for arch in amd64 arm64; do
  file="Admin-Tower_0.1.0_${arch}.deb"
  test "$(dpkg-deb --field "$file" Architecture)" = "$arch"
  test "$(dpkg-deb --field "$file" Version)" = 0.1.0
  sbom="${file%.deb}.cdx.json"
  for artifact in "$file" "$sbom"; do
    gh attestation verify "$artifact" --repo "$repo" \
      --signer-workflow "$repo/.github/workflows/validate.yml" \
      --source-digest "$expected" --source-ref refs/heads/main
  done
  jq -e --arg sha "$(sha256sum "$file" | cut -d' ' -f1)" --arg source "$expected" '
    .metadata.component |
      any(.hashes[]; .alg == "SHA-256" and .content == $sha) and
      any(.properties[]; .name == "admin-tower:source-commit" and .value == $source)
  ' "$sbom"
done
```

### Upgrade and rollback

Close the app and back up the entire private profile at
`${XDG_DATA_HOME:-$HOME/.local/share}/io.github.admintower.desktop`
with its ownership and permissions before installing. Keep your verified
previous installer. To roll back, close the app, preserve the newer profile
separately, reinstall the previous package and restore its matching backup.
Reopen the inventory and compare unresolved run IDs with both copies.
A restored profile can lack newer dispatches. Check remote state before
continuing. Desktop rollback leaves remote changes in place.
