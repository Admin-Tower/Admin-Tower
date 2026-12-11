#!/usr/bin/env bash
# Run as the normal user on a disposable test controller, with Docker and KVM.
set -euo pipefail

if [[ $# != 2 || ! -f $1 || ! -f $2 ]]; then
  echo "Usage: $0 VERIFIED_UBUNTU_CLOUD_IMAGE VERIFIED_PACKAGE.deb" >&2
  exit 2
fi

tests=$(dirname -- "$(realpath -- "$0")")
package=$(realpath -- "$2")
if [[ -z ${ADMIN_TOWER_VM_KEY:-} ]]; then
  exec bash "$tests/with-ubuntu-vm.sh" "$1" -- bash "$0" "$1" "$package"
fi

ssh_args=(-n -F /dev/null -p "$ADMIN_TOWER_VM_SSH_PORT" -i "$ADMIN_TOWER_VM_KEY"
          -o BatchMode=yes -o StrictHostKeyChecking=yes
          -o "UserKnownHostsFile=$ADMIN_TOWER_VM_KNOWN_HOSTS"
          -o ConnectTimeout=3 ubuntu@127.0.0.1)
ssh "${ssh_args[@]}" 'test "$(lsb_release -rs)" = 24.04 && sudo apt-get -o APT::Update::Error-Mode=any update && sudo env DEBIAN_FRONTEND=noninteractive apt-get -y dist-upgrade'
boot=$(ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id')
ssh "${ssh_args[@]}" 'sudo systemctl reboot' || true
ready=false
for ((attempt = 0; attempt < 60; attempt++)); do
  if new_boot=$(ssh "${ssh_args[@]}" 'cat /proc/sys/kernel/random/boot_id; test ! -f /run/reboot-required' 2>/dev/null) &&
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

docker run --rm --network host --shm-size=256m \
  --env ADMIN_TOWER_VM_SSH_PORT \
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
  '
ssh "${ssh_args[@]}" 'test "$(lsb_release -rs)" = 26.04 && lsb_release -ds && systemctl is-system-running && systemctl is-active ssh.socket systemd-networkd.service'
