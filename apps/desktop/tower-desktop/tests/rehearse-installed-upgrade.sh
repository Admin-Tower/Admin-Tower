#!/usr/bin/env bash
# Run as the normal user on a disposable test controller, with Docker and KVM.
set -euo pipefail

if [[ $# -lt 2 || $# -gt 3 || ! -f $1 || ! -f $2 || ${3:-reboot} != @(reboot|restore|first-host) ]]; then
  echo "Usage: $0 VERIFIED_UBUNTU_CLOUD_IMAGE VERIFIED_PACKAGE.deb [reboot|restore|first-host]" >&2
  exit 2
fi

tests=$(dirname -- "$(realpath -- "$0")")
package=$(realpath -- "$2")
mode=${3:-reboot}
if [[ -z ${ADMIN_TOWER_VM_KEY:-} ]]; then
  case "$mode" in
    restore) export ADMIN_TOWER_VM_SNAPSHOT=1 ;;
    reboot) export ADMIN_TOWER_VM_UEFI=1 ;;
  esac
  exec bash "$tests/with-ubuntu-vm.sh" "$1" -- bash "$0" "$1" "$package" "$mode"
fi

ssh_args=(-n -F /dev/null -p "$ADMIN_TOWER_VM_SSH_PORT" -i "$ADMIN_TOWER_VM_KEY"
          -o BatchMode=yes -o StrictHostKeyChecking=yes
          -o "UserKnownHostsFile=$ADMIN_TOWER_VM_KNOWN_HOSTS"
          -o ConnectTimeout=3 ubuntu@127.0.0.1)
if [[ $mode == first-host ]]; then
  before=$(ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id && sha256sum /var/lib/dpkg/status')
else
  # Prepare the disposable guest deterministically even while Noble updates phase in.
  ssh "${ssh_args[@]}" 'test "$(lsb_release -rs)" = 24.04 &&
    sudo apt-get -o APT::Update::Error-Mode=any update &&
    sudo env DEBIAN_FRONTEND=noninteractive apt-get -o APT::Get::Always-Include-Phased-Updates=true -y dist-upgrade'
  boot=$(ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id')
  ssh "${ssh_args[@]}" 'sudo systemctl reboot' || true
  ready=false
  for ((attempt = 0; attempt < 60; attempt++)); do
    if new_boot=$(timeout 8s ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id; test ! -f /run/reboot-required' 2>/dev/null) &&
        [[ -n $new_boot && $new_boot != "$boot" ]]; then
      ready=true
      break
    fi
    sleep 2
  done
  if [[ $ready != true ]]; then
    echo 'The Ubuntu 24.04 guest did not return after its preparatory reboot.' >&2
    exit 1
  fi
  ssh "${ssh_args[@]}" 'systemctl is-active ssh.socket systemd-networkd.service'

  if [[ $mode == restore ]]; then
    ssh "${ssh_args[@]}" 'sync'
    python3 "$tests/vm-snapshot.py" save
    echo 'Saved pre-upgrade checkpoint of Ubuntu 24.04.'
  fi
fi

# The controller alone can access QMP. The app writes the observed run ID
# through the controller container's output stream.
restore_on_installer() {
  local run=$1
  [[ $run =~ ^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$ ]] || return 1
  for ((attempt = 0; attempt < 120; attempt++)); do
    if timeout 8s ssh "${ssh_args[@]}" "systemctl is-active --quiet admin-tower-release-$run.service &&
      sudo test -s /var/log/dist-upgrade/main.log &&
      sudo test -f /var/lib/admin-tower/release-upgrades/$run/installer-started"; then
      echo "Interrupting active Ubuntu installer for run $run."
      python3 "$tests/vm-snapshot.py" load || return
      for ((retry = 0; retry < 20; retry++)); do
        if timeout 8s ssh "${ssh_args[@]}" "test \"\$(lsb_release -rs)\" = 24.04 &&
          sudo test ! -f /var/lib/admin-tower/release-upgrades/$run/installer-started"; then
          echo "Restored pre-upgrade checkpoint for run $run."
          return
        fi
        sleep 2
      done
      echo 'The restored guest did not return over SSH.' >&2
      return 1
    fi
    sleep 2
  done
  echo 'The Ubuntu installer did not start before the checkpoint restore deadline.' >&2
  return 1
}

if ! docker run --rm --network host --shm-size=256m \
  --env ADMIN_TOWER_VM_SSH_PORT \
  --env ADMIN_TOWER_WEBDRIVER_PORT \
  --env "ADMIN_TOWER_REHEARSAL_MODE=$mode" \
  --mount "type=bind,src=$tests/rehearse-installed-upgrade.py,dst=/tmp/rehearse.py,readonly" \
  --mount "type=bind,src=$package,dst=/tmp/admin-tower.deb,readonly" \
  --mount "type=bind,src=$ADMIN_TOWER_VM_KEY,dst=/tmp/guest-key,readonly" \
  --mount "type=bind,src=$ADMIN_TOWER_VM_KNOWN_HOSTS,dst=/tmp/guest-known-hosts,readonly" \
  ubuntu:26.04 bash -euc '
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends /tmp/admin-tower.deb xvfb xauth webkitgtk-webdriver python3 dbus ansible-core openssh-client
    dpkg-query -W -f="\${db:Status-Status}\n" admin-tower | grep -Fx installed
    useradd --create-home pilot
    install -d -m700 -o pilot /home/pilot/.ssh /home/pilot/runtime
    install -m600 -o pilot /tmp/guest-key /home/pilot/.ssh/pilot
    install -m600 -o pilot /tmp/guest-known-hosts /home/pilot/.ssh/known_hosts
    runuser -u pilot -- env HOME=/home/pilot XDG_DATA_HOME=/home/pilot/data \
      XDG_CONFIG_HOME=/home/pilot/config XDG_CACHE_HOME=/home/pilot/cache XDG_RUNTIME_DIR=/home/pilot/runtime \
      GDK_BACKEND=x11 TAURI_WEBVIEW_AUTOMATION=true \
      dbus-run-session -- xvfb-run -a python3 /tmp/rehearse.py
  ' | while IFS= read -r line; do
    printf '%s\n' "$line"
    if [[ $mode == restore && $line == 'Restore checkpoint for run '* ]]; then
      restore_on_installer "${line#Restore checkpoint for run }" || exit 1
    fi
  done; then
  timeout 15s ssh "${ssh_args[@]}" 'lsb_release -ds; systemctl --failed --no-pager;
    apt-get -s dist-upgrade | grep -E "^(Inst|Remv) " || true;
    sudo journalctl -b -u grub2-common.service --no-pager -n 25' || true
  exit 1
fi

if [[ $mode == first-host ]]; then
  after=$(ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id && sha256sum /var/lib/dpkg/status')
  test "$before" = "$after"
  echo "Reviews preserved the guest boot ID and dpkg status."
  exit 0
fi
if [[ $mode == restore ]]; then
  expected=24.04
else
  expected=26.04
fi
ssh "${ssh_args[@]}" "test \"\$(lsb_release -rs)\" = $expected && lsb_release -ds &&
  systemctl is-system-running && systemctl is-active ssh.socket systemd-networkd.service"
