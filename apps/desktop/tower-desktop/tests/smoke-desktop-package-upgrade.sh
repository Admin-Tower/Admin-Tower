#!/usr/bin/env bash
# Run inside a disposable Ubuntu amd64 environment. This installs both packages.
set -euo pipefail

if [[ $# != 2 || ! -f $1 || ! -f $2 || $EUID != 0 ]]; then
  echo "Usage (as root in a disposable Ubuntu guest): $0 PREVIOUS.deb CANDIDATE.deb" >&2
  exit 2
fi

previous=$(realpath -- "$1")
candidate=$(realpath -- "$2")
if cmp -s -- "$previous" "$candidate"; then
  echo "Use distinct previous and candidate package builds." >&2
  exit 2
fi
previous_version=$(dpkg-deb --field "$previous" Version)
candidate_version=$(dpkg-deb --field "$candidate" Version)
if ! dpkg --compare-versions "$candidate_version" ge "$previous_version"; then
  echo "The candidate package must be at least as new as the previous package." >&2
  exit 2
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends "$previous" xvfb xauth webkitgtk-webdriver python3 dbus

fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
run_user=at-smoke-${fixture##*.}
useradd --no-create-home --home-dir "$fixture" "$run_user"
trap 'userdel "$run_user"; rm -rf -- "$fixture"' EXIT
install -d -m 0700 -o "$run_user" "$fixture/runtime" "$fixture/data" "$fixture/data/io.github.admintower.desktop"
chown "$run_user" "$fixture"

cat > "$fixture/check.py" <<'PY'
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.request

root = Path(os.environ['XDG_DATA_HOME']) / 'io.github.admintower.desktop'
endpoint = 'http://127.0.0.1:4444'
host_id = 'e0d00a51-8ec2-4c36-ab65-d8713bad8ea5'
group_id = '67d6aabc-926f-4e8d-a5b1-d96158010b19'
run_id = '34f3848d-8871-4f37-8aa9-b096e8fd6800'
host = {'id': host_id, 'settings': {
    'name': 'Persisted upgrade host', 'address': '127.0.0.1', 'port': 1,
    'username': 'fixture', 'authentication': {'kind': 'keyFile', 'filename': 'fixture'},
}}
group = {'id': group_id, 'name': 'Persisted upgrade group', 'memberIds': [host_id]}
files = {'hosts.json': {'version': 2, 'hosts': [host], 'groups': [group]},
         'release-upgrade.json': {
             'id': run_id, 'state': 'unknown', 'message': 'Unresolved pre-upgrade fixture.',
             'current': 'Ubuntu 24.04.5 LTS', 'target': '26.04.1 LTS',
             'approvedAt': 0, 'host': host,
         }}


def api(method, path, body=None):
    payload = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(endpoint + path, data=payload, method=method,
                                     headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=30) as reply:
        return json.load(reply)['value']


def driver_ready():
    try:
        return api('GET', '/status')['ready']
    except OSError:
        return False


def read_native(sid, command):
    result = api('POST', f'/session/{sid}/execute/async', {
        'script': 'const done=arguments[arguments.length-1]; window.__TAURI_INTERNALS__.invoke(arguments[0]).then(done, error => done({ error: String(error) }));',
        'args': [command],
    })
    assert not isinstance(result, dict) or 'error' not in result, result
    return result


if sys.argv[1] == 'seed':
    for name, value in files.items():
        with os.fdopen(os.open(root / name, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), 'w') as stream:
            json.dump(value, stream)

with subprocess.Popen(['WebKitWebDriver', '--host=127.0.0.1', '--port=4444']) as driver:
    try:
        for _ in range(60):
            if driver_ready():
                break
            time.sleep(0.5)
        sid = api('POST', '/session', {'capabilities': {'alwaysMatch': {
            'webkitgtk:browserOptions': {'binary': '/usr/bin/tower-desktop'},
        }}})['sessionId']
        try:
            assert read_native(sid, 'list_hosts') == [host]
            assert read_native(sid, 'list_host_groups') == [group]
            journal = read_native(sid, 'latest_release_upgrade')
            assert journal['id'] == run_id and journal['state'] == 'unknown'
            assert journal['host']['id'] == host_id
            for name in files:
                print(name, hashlib.sha256((root / name).read_bytes()).hexdigest())
        finally:
            api('DELETE', f'/session/{sid}')
    finally:
        driver.terminate()
PY

check() {
  runuser -u "$run_user" -- env HOME="$fixture" XDG_DATA_HOME="$fixture/data" \
    XDG_RUNTIME_DIR="$fixture/runtime" XDG_CONFIG_HOME="$fixture/config" \
    XDG_CACHE_HOME="$fixture/cache" GDK_BACKEND=x11 TAURI_WEBVIEW_AUTOMATION=true \
    dbus-run-session -- xvfb-run -a python3 "$fixture/check.py" "$1"
}

check seed > "$fixture/before"
backup="$fixture/previous-profile"
cp -a -- "$fixture/data/io.github.admintower.desktop" "$backup"

apt-get install -y --reinstall --no-install-recommends "$candidate"
test "$(dpkg-query -W -f='${Version}' admin-tower)" = "$candidate_version"
dpkg-deb --extract "$candidate" "$fixture/candidate"
cmp -- "$fixture/candidate/usr/bin/tower-desktop" /usr/bin/tower-desktop
check verify > "$fixture/after"
diff -u "$fixture/before" "$fixture/after"
printf 'Package replacement %s → %s preserved host, group and unresolved journal identities.\n' \
  "$previous_version" "$candidate_version"

# Preserve the post-upgrade profile while restoring the exact pre-upgrade backup.
apt-get install -y --allow-downgrades --reinstall --no-install-recommends "$previous"
test "$(dpkg-query -W -f='${Version}' admin-tower)" = "$previous_version"
dpkg-deb --extract "$previous" "$fixture/previous"
cmp -- "$fixture/previous/usr/bin/tower-desktop" /usr/bin/tower-desktop
mv -- "$fixture/data/io.github.admintower.desktop" "$fixture/candidate-profile"
cp -a -- "$backup" "$fixture/data/io.github.admintower.desktop"
check verify > "$fixture/restored"
diff -u "$fixture/before" "$fixture/restored"
printf 'Rollback to %s reopened the restored profile and original unresolved journal.\n' \
  "$previous_version"
