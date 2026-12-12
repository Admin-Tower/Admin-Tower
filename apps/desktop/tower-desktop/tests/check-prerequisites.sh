#!/usr/bin/env bash
# Read-only preflight, also usable before installing workspace dependencies.
set -eu
missing=0
need() { command -v "$1" >/dev/null || { echo "Missing command: $1" >&2; missing=1; }; }
case ${1:-native} in
  native|transport|vm) ;;
  *) echo 'Expected native, transport or vm' >&2; exit 2 ;;
esac
for tool in node pnpm rustup cargo cc pkg-config; do need "$tool"; done
for lib in webkit2gtk-4.1 gtk+-3.0 ayatana-appindicator3-0.1 librsvg-2.0 openssl; do
  pkg-config --exists "$lib" || { echo "Missing development package for $lib" >&2; missing=1; }
done
if [[ ${1:-native} != native ]]; then
  for tool in /usr/bin/ansible /usr/bin/python3 ssh ssh-agent ssh-keygen ssh-add htop; do need "$tool"; done
  /usr/bin/python3 -c 'import paramiko' || { echo 'Missing python3-paramiko' >&2; missing=1; }
  htop --help | grep -q -- '--readonly' || { echo 'Need htop with --readonly' >&2; missing=1; }
fi
if [[ ${1:-} == vm ]]; then
  for tool in qemu-img qemu-system-x86_64 genisoimage; do need "$tool"; done
  [[ -r /dev/kvm && -w /dev/kvm ]] || { echo 'Need read/write access to /dev/kvm' >&2; missing=1; }
fi
exit "$missing"
