#!/usr/bin/env bash
# Run only under with-ubuntu-vm.sh with ADMIN_TOWER_VM_SNAPSHOT=1.
set -euo pipefail
: "${ADMIN_TOWER_VM_QMP:?Enable a private QEMU snapshot monitor}"
tests=$(dirname "$(realpath -- "$0")")
ssh_args=(-F /dev/null -p "$ADMIN_TOWER_VM_SSH_PORT" -i "$ADMIN_TOWER_VM_KEY" -o BatchMode=yes -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$ADMIN_TOWER_VM_KNOWN_HOSTS" -o ConnectTimeout=3 "$ADMIN_TOWER_VM_SSH_USER@127.0.0.1")
old=$(ssh "${ssh_args[@]}" uname -r)
python3 "$tests/vm-snapshot.py" save
pnpm nx run tower-desktop:test-ubuntu-kernel --excludeTaskDependencies --output-style=static
new=$(ssh "${ssh_args[@]}" uname -r)
test "$new" != "$old"
old_boot=$(ssh "${ssh_args[@]}" cat /proc/sys/kernel/random/boot_id)
ssh "${ssh_args[@]}" 'sudo -n /usr/bin/python3 -' "$old" <<'PY'
import re, subprocess, sys
from pathlib import Path
kernel = sys.argv[1]
menu = Path('/boot/grub/grub.cfg').read_text()
submenu = next(re.finditer(r"^submenu .*?\$menuentry_id_option '([^']+)'", menu, re.M))
entry = next(match for match in re.finditer(r"^\s*menuentry .*?\$menuentry_id_option '([^']+)'", menu, re.M)
             if ('gnulinux-' + kernel + '-advanced-') in match[1])
subprocess.run(['/usr/sbin/grub-reboot', submenu[1] + '>' + entry[1]], check=True)
subprocess.run(['/usr/sbin/shutdown', '-r', '+0'], check=True)
PY
observation=
for ((attempt=0; attempt<90; attempt++)); do
  if observation=$(ssh "${ssh_args[@]}" 'uname -r; cat /proc/sys/kernel/random/boot_id' 2>/dev/null) &&
     [[ $observation == "$old"$'\n'* && ${observation#*$'\n'} != "$old_boot" ]]; then
    printf 'GRUB fallback verified %s after %s\n' "$old" "$new"
    break
  fi
  sleep 2
done
[[ $observation == "$old"$'\n'* && ${observation#*$'\n'} != "$old_boot" ]]
python3 "$tests/vm-snapshot.py" load
for ((attempt=0; attempt<30; attempt++)); do
  if observation=$(ssh "${ssh_args[@]}" 'uname -r; systemctl is-system-running' 2>/dev/null) && [[ $observation == "$old"$'\n'running ]]; then
    printf 'Snapshot restoration verified %s with SSH and healthy systemd\n' "$old"
    exit 0
  fi
  sleep 2
done
exit 1
