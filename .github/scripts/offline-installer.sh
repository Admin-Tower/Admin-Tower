#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 5 || ! $4 =~ ^[0-9a-f]{40}$ || ! $5 =~ ^refs/heads/(main|dev)$ ]]; then
  echo 'Usage: offline-installer.sh PACKAGE BUNDLE TRUSTED_ROOT COMMIT refs/heads/main' >&2
  exit 2
fi
package=$1 bundle=$2 root=$3 commit=$4 ref=$5
verify() {
  gh attestation verify "$1" --repo Admin-Tower/Admin-Tower \
    --signer-workflow Admin-Tower/Admin-Tower/.github/workflows/validate.yml \
    --source-digest "$commit" --source-ref "$ref" \
    --bundle "$bundle" --custom-trusted-root "$root"
}
verify "$package"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp -- "$package" "$tmp/altered.deb"
printf '\0' >> "$tmp/altered.deb"
if verify "$tmp/altered.deb"; then
  echo 'Unexpectedly accepted altered bytes' >&2
  exit 1
fi
echo 'Verified original installer and rejected altered copy.'
