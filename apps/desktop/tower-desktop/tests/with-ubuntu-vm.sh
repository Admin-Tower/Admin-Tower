#!/usr/bin/env bash
# Run a local test command with SSH access to a disposable cloud-image VM.
set -euo pipefail
umask 077

if [[ $# -lt 3 || $2 != -- || ! -r $1 ]]; then
  echo "Usage: $0 VERIFIED_CLOUD_IMAGE -- TEST_COMMAND [ARG ...]" >&2
  exit 2
fi

image=$(realpath -- "$1")
shift 2
evidence=$(mktemp -d "${ADMIN_TOWER_VM_EVIDENCE_ROOT:-$PWD}/admin-tower-vm-XXXXXXXX")
guest=$(mktemp -d "${ADMIN_TOWER_VM_WORK_ROOT:-$PWD}/.admin-tower-guest-XXXXXXXX")
vm_pid=
test_pid=
monitor=
cleanup() {
  local result=$?
  trap - EXIT INT TERM
  if [[ -n $test_pid ]]; then
    kill -TERM -- "-$test_pid" 2>/dev/null || true
    for ((attempt = 0; attempt < 20; attempt++)); do
      kill -0 -- "-$test_pid" 2>/dev/null || break
      sleep 0.1
    done
    kill -KILL -- "-$test_pid" 2>/dev/null || true
    wait "$test_pid" 2>/dev/null || true
  fi
  if [[ -n $vm_pid ]]; then
    kill -TERM "$vm_pid" 2>/dev/null || true
    wait "$vm_pid" 2>/dev/null || true
  fi
  rm -rf -- "$guest"
  if [[ -n $monitor ]]; then
    rm -rf -- "$monitor"
  fi
  printf 'VM evidence: %s\n' "$evidence"
  exit "$result"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

ssh-keygen -q -t ed25519 -N '' -f "$guest/client"
ssh-keygen -q -t ed25519 -N '' -f "$guest/host"
cat > "$guest/meta-data" <<'EOF'
instance-id: admin-tower-disposable
local-hostname: admin-tower-disposable
EOF
cat > "$guest/user-data" <<EOF
#cloud-config
disable_root: true
ssh_pwauth: false
ssh_deletekeys: true
ssh_genkeytypes: []
ssh_keys:
  ed25519_private: |
$(sed 's/^/    /' "$guest/host")
  ed25519_public: $(cat "$guest/host.pub")
ssh_authorized_keys:
  - $(cat "$guest/client.pub")
EOF
genisoimage -quiet -output "$guest/seed.iso" -volid cidata -joliet -rock "$guest/user-data" "$guest/meta-data"
qemu-img create -f qcow2 -F qcow2 -b "$image" "$guest/guest.qcow2" 22G

ssh_port=${ADMIN_TOWER_VM_SSH_PORT:-42229}
ssh_user=${ADMIN_TOWER_VM_SSH_USER:-ubuntu}
[[ $ssh_user =~ ^[a-z][a-z0-9_-]*$ ]] || exit 2
printf '[127.0.0.1]:%s %s\n' "$ssh_port" "$(cut -d' ' -f1-2 "$guest/host.pub")" > "$guest/known_hosts"
monitor_args=()
if [[ ${ADMIN_TOWER_VM_SNAPSHOT:-} == 1 ]]; then
  # Keep the Unix socket path below the kernel limit even in a deep checkout.
  monitor=$(mktemp -d /tmp/admin-tower-monitor-XXXXXXXX)
  monitor_args=(-qmp "unix:$monitor/qmp,server=on,wait=off")
  export ADMIN_TOWER_VM_QMP="$monitor/qmp"
fi
firmware_args=()
machine=(qemu-system-x86_64 -accel kvm -cpu host)
attempts=60
if [[ ${ADMIN_TOWER_VM_ARCH:-amd64} == arm64 ]]; then
  machine=(qemu-system-aarch64 -machine virt -accel tcg -cpu max)
  attempts=240
  # Boot the kernel and initramfs extracted from the same verified Debian guest.
  : "${ADMIN_TOWER_ARM_KERNEL:?Provide the verified image kernel}"
  : "${ADMIN_TOWER_ARM_INITRD:?Provide its matching initramfs}"
  firmware_args=(
    -kernel "$ADMIN_TOWER_ARM_KERNEL" -initrd "$ADMIN_TOWER_ARM_INITRD"
    -append "console=ttyAMA0 root=/dev/vda1 ro rootwait"
  )
elif [[ ${ADMIN_TOWER_VM_ARCH:-amd64} != amd64 ]]; then
  echo 'Expected amd64 or arm64' >&2
  exit 2
elif [[ ${ADMIN_TOWER_VM_UEFI:-} == 1 ]]; then
  cp /usr/share/OVMF/OVMF_VARS_4M.fd "$guest/uefi-vars.fd"
  firmware_args=(
    -drive file=/usr/share/OVMF/OVMF_CODE_4M.fd,if=pflash,format=raw,readonly=on
    -drive "file=$guest/uefi-vars.fd,if=pflash,format=raw"
  )
fi
"${machine[@]}" -smp 4 -m 4096 -display none \
  -serial "file:$evidence/guest.log" \
  -drive "file=$guest/guest.qcow2,if=virtio,node-name=guest-disk" \
  -drive "file=$guest/seed.iso,format=raw,if=virtio,readonly=on" \
  -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:$ssh_port-:22" \
  "${monitor_args[@]}" \
  "${firmware_args[@]}" \
  > "$evidence/qemu.log" 2>&1 &
vm_pid=$!

ssh_args=(-n -F /dev/null -p "$ssh_port" -i "$guest/client" -o BatchMode=yes
          -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$guest/known_hosts"
          -o ConnectTimeout=3 "$ssh_user@127.0.0.1")
for ((attempt = 0; attempt < attempts; attempt++)); do
  kill -0 "$vm_pid"
  if ssh "${ssh_args[@]}" true 2>/dev/null; then
    break
  fi
  sleep 2
done
ssh "${ssh_args[@]}" 'cloud-init status --wait; result=$?; test "$result" = 0 || test "$result" = 2 || exit "$result"; cat /etc/os-release' | tee "$evidence/guest-version.log"

export ADMIN_TOWER_VM_SSH_PORT="$ssh_port"
export ADMIN_TOWER_VM_SSH_USER="$ssh_user"
export ADMIN_TOWER_VM_KEY="$guest/client"
export ADMIN_TOWER_VM_KNOWN_HOSTS="$guest/known_hosts"
export ADMIN_TOWER_VM_EVIDENCE="$evidence"
setsid "$@" > "$evidence/test.log" 2>&1 &
test_pid=$!
wait "$test_pid"
test_pid=
