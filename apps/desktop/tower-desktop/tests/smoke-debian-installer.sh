#!/usr/bin/env bash
# Run inside a disposable Ubuntu environment matching the package architecture. This installs the package.
set -euo pipefail

if [[ $# != 1 || ! -f $1 || $EUID != 0 ]]; then
  echo "Usage (as root in a disposable Ubuntu guest): $0 PACKAGE.deb" >&2
  exit 2
fi

# Only write fixed stage names. Container output can contain package URLs or credentials.
stage() {
  if [[ -d /evidence ]]; then printf '%s\n' "$1" >> /evidence/guest.log; fi
}
stage 'Installing package'
package=$(realpath -- "$1")
package_version=$(dpkg-deb --field "$package" Version)
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends "$package" xvfb xauth webkitgtk-webdriver python3 dbus
dpkg-query -W -f='${db:Status-Status}\n' admin-tower | grep -Fx installed

stage 'Preparing isolated profile'
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
run_user=at-smoke-${fixture##*.}
useradd --no-create-home --home-dir "$fixture" "$run_user"
trap 'userdel "$run_user"; rm -rf -- "$fixture"' EXIT
install -d -m 0700 -o "$run_user" "$fixture/runtime"
chown "$run_user" "$fixture"

cat > "$fixture/check.py" <<'PY'
import base64
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.request

endpoint = 'http://127.0.0.1:4444'
route = '/automation/upgrade-readiness'
run_id = 'e0d00a51-8ec2-4c36-ab65-d8713bad8ea5'
root = Path(os.environ['XDG_DATA_HOME']) / 'io.github.admintower.desktop'


def api(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(endpoint + path, data=data, method=method,
                                     headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=30) as reply:
        return json.load(reply)['value']


def wait_for(check):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(0.5)
    raise RuntimeError('Timed out waiting for the installed desktop app')


def session():
    return api('POST', '/session', {'capabilities': {'alwaysMatch': {
        'webkitgtk:browserOptions': {'binary': '/usr/bin/tower-desktop'},
    }}})['sessionId']


def script(session_id, source):
    return api('POST', f'/session/{session_id}/execute/sync', {'script': source, 'args': []})


def check_journal():
    sid = session()
    try:
        origin = script(sid, 'return location.origin;')
        api('POST', f'/session/{sid}/url', {'url': origin + route})
        wait_for(lambda: 'Installer smoke host · Outcome unconfirmed' in
                 script(sid, 'return document.body?.innerText || "";'))
        assert json.loads(journal.read_text())['id'] == run_id
    except Exception:
        capture_failure(sid)
        raise
    finally:
        api('DELETE', f'/session/{sid}')


def capture_failure(sid):
    # The disposable guest contains only the synthetic profile. Hide arbitrary text.
    try:
        script(sid, '''
            const style = document.createElement('style');
            style.textContent = '* { color: transparent !important; text-shadow: none !important; } img,canvas,svg,video { visibility:hidden !important; }';
            document.head.append(style);
        ''')
        data = base64.b64decode(api('GET', f'/session/{sid}/screenshot'), validate=True)
        if data.startswith(b'\x89PNG\r\n\x1a\n'):
            (Path(os.environ['HOME']) / 'failure.png').write_bytes(data)
    except Exception:
        pass


def driver_ready():
    try:
        return api('GET', '/status')['ready']
    except OSError:
        return False


with subprocess.Popen(['WebKitWebDriver', '--host=127.0.0.1', '--port=4444']) as driver:
    try:
        wait_for(driver_ready)
        sid = session()
        try:
            wait_for(lambda: root.is_dir())
            assert root.stat().st_mode & 0o777 == 0o700
            # Probe only the disposable empty profile, without starting automation.
            wait_for(lambda: script(sid, 'return typeof window.__TAURI_INTERNALS__?.invoke === "function";'))
            ipc = api('POST', f'/session/{sid}/execute/async', {'args': [], 'script': '''
                const done = arguments[arguments.length - 1];
                const invoke = window.__TAURI_INTERNALS__.invoke;
                Promise.all([
                    invoke('list_hosts').then(rows => Array.isArray(rows) && rows.length === 0),
                    invoke('host_trust', {}).then(() => false, e => String(e).includes('missing required key')),
                    invoke('host_trust', {id:'invalid'}).then(() => false, e => String(e).includes('Invalid host ID')),
                    invoke('unknown_inventory_command').then(() => false, () => true),
                ]).then(done, () => done([]));
            '''})
            assert ipc == [True] * 4, f'Installed IPC scope check failed: {ipc}'
            print('Installed IPC accepted the empty inventory and rejected unscoped requests', flush=True)
            wait_for(lambda: script(sid, '''
                const about = [...document.querySelectorAll('button')]
                    .find(button => button.textContent.trim() === 'About Admin Tower');
                if (!about) return false;
                about.click();
                return true;
            '''))
            wait_for(lambda: script(sid, '''
                return document.querySelector('[data-desktop-version]')?.textContent.trim();
            ''') == os.environ['ADMIN_TOWER_PACKAGE_VERSION'])
            script(sid, 'document.querySelector("dialog[open]").close();')

            wait_for(lambda: 'Set up your first host' in
                     script(sid, 'return document.body?.innerText || "";'))
            assert script(sid, '''
                return [...document.querySelectorAll('a')].some(link =>
                    link.href.endsWith('/docs/first-host.md'));
            ''')
        except Exception:
            capture_failure(sid)
            raise
        finally:
            api('DELETE', f'/session/{sid}')

        journal = root / 'release-upgrade.json'
        seed = {
            'id': run_id, 'state': 'unknown', 'message': 'Disposable installation fixture.',
            'current': 'Ubuntu 24.04.5 LTS', 'target': '26.04.1 LTS', 'approvedAt': 0,
            'host': {'id': run_id, 'settings': {
                'name': 'Installer smoke host', 'address': '127.0.0.1', 'port': 1,
                'username': 'fixture', 'authentication': {'kind': 'keyFile', 'filename': 'fixture'},
            }},
        }
        with os.fdopen(os.open(journal, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), 'w') as stream:
            json.dump(seed, stream)
        check_journal()
        check_journal()
        print('Installed Debian app reopened the same unresolved upgrade journal.')
    finally:
        driver.terminate()
PY

stage 'Checking installed desktop and journal restart'
runuser -u "$run_user" -- env HOME="$fixture" XDG_DATA_HOME="$fixture/data" \
  XDG_CONFIG_HOME="$fixture/config" XDG_CACHE_HOME="$fixture/cache" \
  XDG_RUNTIME_DIR="$fixture/runtime" \
  ADMIN_TOWER_PACKAGE_VERSION="$package_version" GDK_BACKEND=x11 TAURI_WEBVIEW_AUTOMATION=true \
  dbus-run-session -- xvfb-run -a python3 "$fixture/check.py" || {
    if [[ -d /evidence && -f $fixture/failure.png && ! -L $fixture/failure.png ]]; then
      install -m 0644 "$fixture/failure.png" /evidence/guest.png
    fi
    exit 1
  }
stage 'Checking package removal'

profile="$fixture/data/io.github.admintower.desktop"
journal="$profile/release-upgrade.json"
before=$(sha256sum -- "$journal")
apt-get remove -y admin-tower
test ! -e /usr/bin/tower-desktop
test "$(stat -c '%U:%a' "$profile")" = "$run_user:700"
test "$(stat -c '%U:%a' "$journal")" = "$run_user:600"
test "$(sha256sum -- "$journal")" = "$before"
echo "Removal preserved the private profile and unchanged unresolved journal."
