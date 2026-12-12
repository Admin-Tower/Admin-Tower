#!/usr/bin/env bash
# The VM wrapper supplies an ephemeral SSH identity and a private QMP socket.
set -euo pipefail
umask 077
: "${ADMIN_TOWER_VM_QMP:?Enable VM snapshots}"
[[ -S $ADMIN_TOWER_VM_QMP && $ADMIN_TOWER_VM_SSH_USER == debian ]]
[[ $ADMIN_TOWER_VM_SSH_PORT =~ ^[0-9]+$ ]]
dir=$(dirname "$(realpath "$0")")
out=$ADMIN_TOWER_VM_EVIDENCE
run=$(cat /proc/sys/kernel/random/uuid)
echo "$run" > "$out/run-id"
export ANSIBLE_HOST_KEY_CHECKING=True ANSIBLE_NOCOLOR=1
export ANSIBLE_SSH_ARGS="-F /dev/null -o ControlMaster=no -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=\"$ADMIN_TOWER_VM_KNOWN_HOSTS\" -o GlobalKnownHostsFile=/dev/null"
play() {
  ansible-playbook -i '127.0.0.1,' -u debian --private-key "$ADMIN_TOWER_VM_KEY" \
    -e "ansible_port=$ADMIN_TOWER_VM_SSH_PORT ansible_python_interpreter=/usr/bin/python3 run_id=$run stage=$1" \
    "$dir/debian-release.yml"
}
play baseline
python3 "$dir/vm-snapshot.py" save
play review
digest=$(sha256sum "$out/plan" | cut -d' ' -f1)
echo "Review $out/plan and approve run $run with SHA256 $digest"
for ((i=0; i<900; ++i)); do
  [[ -f $out/approve ]] && break
  sleep 1
done
[[ -f $out/approve && $(cat "$out/approve") == "$run $digest" ]] || exit 1
play apply
python3 "$dir/vm-snapshot.py" load
play restored
echo "Verified Debian 12 -> 13 -> 12 for run $run"
