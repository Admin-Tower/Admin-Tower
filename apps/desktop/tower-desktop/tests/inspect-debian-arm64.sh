#!/usr/bin/env bash
# Extract the matching boot files without mounting the guest or requiring root.
set -euo pipefail
umask 077
if [[ $# != 2 || ! -f $1 || ! -f $2 ]]; then
  echo "Usage: $0 debian-12-generic-arm64.qcow2 SHA512SUMS" >&2
  exit 2
fi
image=$(realpath "$1")
manifest=$(realpath "$2")
name=debian-12-generic-arm64.qcow2
[[ ${image##*/} == "$name" ]]
digest=$(awk -v name="$name" '$2 == name {print $1}' "$manifest")
[[ $digest =~ ^[0-9a-f]{128}$ ]]
printf '%s  %s\n' "$digest" "$image" | sha512sum -c -
tmp=$(mktemp -d "${ADMIN_TOWER_VM_WORK_ROOT:-/tmp}/tower-arm64-XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
qemu-img convert -O raw "$image" "$tmp/disk.raw"
start=$(sfdisk --json "$tmp/disk.raw" | python3 -c '
import json, sys
table = json.load(sys.stdin)["partitiontable"]
roots = [p for p in table["partitions"] if p["type"].upper() == "B921B045-1DF0-41C3-AF44-4C6F280D3FAE"]
if len(roots) != 1 or not roots[0]["node"].endswith(".raw1"):
    raise SystemExit("Expected one ARM64 root on partition 1")
print(roots[0]["start"] * table["sectorsize"])')
dd if="$tmp/disk.raw" of="$tmp/root.raw" bs=4M skip="${start}B" conv=sparse status=none
version=$(debugfs -R 'ls -p /boot' "$tmp/root.raw" | awk -F / '$6 ~ /^vmlinuz-/ {print substr($6,9)}')
[[ $version =~ ^[0-9][0-9.+-]*-arm64$ ]]
export ADMIN_TOWER_ARM_KERNEL="$tmp/vmlinuz" ADMIN_TOWER_ARM_INITRD="$tmp/initrd"
for pair in "vmlinuz-$version vmlinuz" "initrd.img-$version initrd"; do
  (cd "$tmp" && debugfs -R "dump /boot/$pair" root.raw)
done
[[ -s $ADMIN_TOWER_ARM_KERNEL && -s $ADMIN_TOWER_ARM_INITRD ]]
unset ADMIN_TOWER_VM_APPLY
export ADMIN_TOWER_VM_ARCH=arm64 ADMIN_TOWER_VM_SSH_USER=debian ADMIN_TOWER_EXPECT_DISTRO=debian NX_DAEMON=false
bash "$(dirname "$0")/with-ubuntu-vm.sh" "$image" -- \
  pnpm nx run-many -p tower-desktop -t test-linux-inspection test-debian-maintenance \
    --parallel=1 --excludeTaskDependencies --output-style=static
