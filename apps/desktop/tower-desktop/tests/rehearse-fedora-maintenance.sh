#!/usr/bin/env bash
# Only run from with-ubuntu-vm.sh with the verified Fedora 45 cloud image.
set -euo pipefail
umask 077
[[ $ADMIN_TOWER_VM_SSH_USER == fedora && $ADMIN_TOWER_VM_SSH_PORT =~ ^[0-9]+$ ]]
dir=$(dirname "$(realpath "$0")")
out=$ADMIN_TOWER_VM_EVIDENCE
export ANSIBLE_SSH_USETTY=False ANSIBLE_HOST_KEY_CHECKING=True ANSIBLE_NOCOLOR=1
export ANSIBLE_SSH_ARGS="-F /dev/null -o ControlMaster=no -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=\"$ADMIN_TOWER_VM_KNOWN_HOSTS\" -o GlobalKnownHostsFile=/dev/null"
play() {
  ansible-playbook -i '127.0.0.1,' -u fedora --private-key "$ADMIN_TOWER_VM_KEY" \
    -e "ansible_port=$ADMIN_TOWER_VM_SSH_PORT ansible_python_interpreter=/usr/bin/python3 stage=$1" \
    "$dir/fedora-maintenance.yml"
}
keyring=${ADMIN_TOWER_FEDORA_KEYRING:?Supply the trusted Fedora public keyring}
key=$(gpg --no-default-keyring --keyring "$keyring" --armor --export 4F50A6114CD5C6976A7F1179655A4B02F577861E)
[[ -n $key ]]
ADMIN_TOWER_FEDORA_KEY=$(printf '%s\n' "$key" | base64 -w0)
export ADMIN_TOWER_FEDORA_KEY
export ADMIN_TOWER_VM_WORKLOAD=${ADMIN_TOWER_VM_WORKLOAD:-systemd-journald.service}
[[ $ADMIN_TOWER_VM_WORKLOAD =~ ^[a-zA-Z0-9][a-zA-Z0-9_.@-]*\.service$ ]]
play preview
echo "Review $out/plan then write its SHA256 to $out/approve"
for ((i=0; i<900; ++i)); do
  [[ -f $out/approve ]] && break
  sleep 1
done
[[ -f $out/approve && $(cat "$out/approve") == "$(sha256sum "$out/plan" | cut -d' ' -f1)" ]]
play apply
