#!/usr/bin/env bash
# Run only explicitly selected read-only checks in fresh disposable guests.
set -euo pipefail
umask 077
if (( $# < 2 )); then
  echo "Usage: $0 IMAGE_DIRECTORY {bookworm,trixie}-{inspect,preview} ..." >&2
  exit 2
fi
root=$(realpath -- "$1")
shift
tests=$(dirname "$(realpath "$0")")
cd "$tests/../../../.."
unset SSH_AUTH_SOCK SSH_AGENT_PID ADMIN_TOWER_VM_APPLY ADMIN_TOWER_VM_QMP
export ADMIN_TOWER_VM_ARCH=amd64 ADMIN_TOWER_VM_UEFI=0 ADMIN_TOWER_VM_SNAPSHOT=0
export ADMIN_TOWER_VM_SSH_USER=debian ADMIN_TOWER_EXPECT_DISTRO=debian NX_DAEMON=false
export ADMIN_TOWER_VM_WORK_ROOT="$root" ADMIN_TOWER_VM_EVIDENCE_ROOT="$root"
declare -A images=([bookworm]=debian-12-generic-amd64.qcow2 [trixie]=debian-13-generic-amd64.qcow2)
declare -A targets=([inspect]=test-linux-inspection [preview]=test-debian-readiness)
for row; do
  [[ $row =~ ^(bookworm|trixie)-(inspect|preview)$ ]] || { echo 'Unknown matrix row' >&2; exit 2; }
  suite=${row%-*}
  name=${images[$suite]}
  digest=$(awk -v name="$name" '$2 == name {print $1}' "$root/$suite-SHA512SUMS")
  [[ $digest =~ ^[0-9a-f]{128}$ ]] || { echo "Missing or ambiguous checksum for $name" >&2; exit 1; }
  printf '%s  %s\n' "$digest" "$root/$name" | sha512sum -c -
  echo "Running $row"
  bash "$tests/with-ubuntu-vm.sh" "$root/$name" -- pnpm nx run "tower-desktop:${targets[${row#*-}]}" --excludeTaskDependencies --output-style=static
done
