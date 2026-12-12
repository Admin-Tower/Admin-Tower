"""Drive the installed desktop against the loopback guest from with-ubuntu-vm.sh."""
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.request

DRIVER_PORT = int(os.environ.get('ADMIN_TOWER_WEBDRIVER_PORT', '4444'))
ENDPOINT = f'http://127.0.0.1:{DRIVER_PORT}'
HOST_ID = 'e0d00a51-8ec2-4c36-ab65-d8713bad8ea5'
ROOT = Path(os.environ['XDG_DATA_HOME']) / 'io.github.admintower.desktop'
RESTORE = os.environ.get('ADMIN_TOWER_REHEARSAL_MODE') == 'restore'


def api(method, path, body=None):
    payload = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(ENDPOINT + path, data=payload, method=method,
                                     headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=45) as response:
        return json.load(response)['value']


def wait_for(probe, timeout=60):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = probe()
        if result:
            return result
        time.sleep(2)
    raise TimeoutError('Desktop observation did not reach the expected state')


def driver_ready():
    try:
        return api('GET', '/status')['ready']
    except OSError:
        return False


def session():
    return api('POST', '/session', {'capabilities': {'alwaysMatch': {
        'webkitgtk:browserOptions': {'binary': '/usr/bin/tower-desktop'},
    }}})['sessionId']


def execute(sid, source, *args):
    return api('POST', f'/session/{sid}/execute/sync', {'script': source, 'args': list(args)})


def read_page(sid):
    return execute(sid, 'return document.body?.innerText || "";')


def open_review(sid):
    origin = execute(sid, 'return location.origin;')
    api('POST', f'/session/{sid}/url',
        {'url': f'{origin}/automation/upgrade-readiness?host={HOST_ID}'})


def click(sid, element):
    return api('POST', f'/session/{sid}/element/{next(iter(element.values()))}/click', {})


def button(sid, label, timeout=60):
    return wait_for(lambda: execute(sid,
        'return Array.from(document.querySelectorAll("button")).find(el => !el.disabled && (arguments[1] ? el.textContent.trim().startsWith(arguments[0]) : el.textContent.trim() === arguments[0])) ?? null;',
        label.removesuffix('*'), label.endswith('*')), timeout)


def write_inventory():
    ROOT.mkdir(mode=0o700, parents=True, exist_ok=True)
    host = {'id': HOST_ID, 'settings': {
        'name': 'Installed-app rehearsal', 'address': '127.0.0.1', 'username': 'ubuntu',
        'port': int(os.environ['ADMIN_TOWER_VM_SSH_PORT']),
        'authentication': {'kind': 'keyFile', 'filename': 'pilot'},
        'maintenanceCheck': {'kind': 'service', 'target': 'systemd-networkd.service'},
    }}
    with os.fdopen(os.open(ROOT / 'hosts.json', os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), 'w') as stream:
        json.dump({'version': 2, 'groups': [], 'hosts': [host]}, stream)


def rehearse():
    journal = ROOT / 'release-upgrade.json'
    sid = session()
    try:
        open_review(sid)
        click(sid, button(sid, 'Check upgrade readiness'))
        click(sid, button(sid, 'Review release upgrade', 150))
        click(sid, execute(sid, 'return document.querySelector("#release-approval-title").parentElement.querySelector("input[type=checkbox]");'))
        click(sid, button(sid, 'Start upgrade to 26.04*'))
        wait_for(lambda: 'Refreshing current Ubuntu package indexes.' in read_page(sid), 240)
        run = json.loads(journal.read_text())
        assert run['current'].startswith('Ubuntu 24.04')
        assert run['target'].startswith('26.04')
        print(f'Observed live installer output for run {run["id"]}', flush=True)
    except Exception:
        print(read_page(sid), flush=True)
        raise
    finally:
        api('DELETE', f'/session/{sid}')

    sid = session()
    try:
        open_review(sid)
        assert json.loads(journal.read_text())['id'] == run['id']
        print(f'Reopened the installed app for run {run["id"]}', flush=True)
        if RESTORE:
            print(f'Restore checkpoint for run {run["id"]}', flush=True)
            wait_for(lambda: 'The host has no record of this upgrade.' in read_page(sid), 420)
            click(sid, button(sid, 'Verify restored host'))
            click(sid, button(sid, 'Verify and close upgrade'))

        def verify():
            saved = json.loads(journal.read_text())
            assert saved['id'] == run['id']
            if saved['state'] == 'failed':
                raise RuntimeError(saved['message'])
            expected = 'restored' if RESTORE else 'successful'
            label = '· Recovery verified' if RESTORE else '· Verified'
            return saved['state'] == expected and label in read_page(sid)

        wait_for(verify, 120 if RESTORE else 3600)
        saved = json.loads(journal.read_text())
        print(json.dumps({key: saved[key] for key in ('id', 'current', 'target', 'state', 'message')}))
    except Exception:
        print(read_page(sid), flush=True)
        raise
    finally:
        api('DELETE', f'/session/{sid}')


def rehearse_first_host():
    sid = session()
    try:
        wait_for(lambda: 'Set up your first host' in read_page(sid))
        assert execute(sid, 'return [...document.links].some(link => link.href.endsWith("/docs/first-host.md"));')
        click(sid, button(sid, 'Check Ansible'))
        wait_for(lambda: 'ansible [core' in read_page(sid))
        click(sid, button(sid, 'Add host'))

        values = {
            'name': 'New fixture',
            'address': '127.0.0.1',
            'username': os.environ.get('ADMIN_TOWER_VM_SSH_USER', 'ubuntu'),
            'port': os.environ['ADMIN_TOWER_VM_SSH_PORT'],
        }
        for field, value in values.items():
            assert execute(sid, """
                const input = document.querySelector('[formcontrolname="' + arguments[0] + '"]');
                if (!input) return false;
                input.value = arguments[1];
                input.dispatchEvent(new Event('input', { bubbles: true }));
                return true;
            """, field, value), field

        def select(field, label):
            assert execute(sid, """
                const select = document.querySelector('mat-select[formcontrolname="' + arguments[0] + '"]');
                if (!select) return false;
                select.click();
                return true;
            """, field)
            wait_for(lambda: execute(sid, """
                const option = [...document.querySelectorAll('mat-option')].find(el => el.textContent.trim() === arguments[0]);
                if (!option) return false;
                option.click();
                return true;
            """, label))

        select('kind', 'Key file in ~/.ssh')
        select('identity', 'pilot')
        wait_for(lambda: execute(sid, '''
            const button = [...document.querySelectorAll('button')].find(el => !el.disabled && el.textContent.trim() === 'Save host');
            if (!button) return false;
            button.click();
            return true;
        '''))
        wait_for(lambda: 'Host saved.' in read_page(sid))
        wait_for(lambda: execute(sid, '''
            const button = document.querySelector('button[aria-label="Ping New fixture"]');
            if (!button || button.disabled) return false;
            button.click();
            return true;
        '''))
        wait_for(lambda: execute(sid, 'return document.querySelector("[data-ping-status=successful]") !== null;'))
        inventory = json.loads((ROOT / 'hosts.json').read_text())
        assert len(inventory['hosts']) == 1
        print('Fresh installed profile saved one host and passed real Ansible Quick Ping.', flush=True)
        wait_for(lambda: execute(sid, '''
            const box = document.querySelector('input[aria-label^="Select New fixture ("]');
            if (!box || box.disabled) return false;
            if (!box.checked) box.click();
            return true;
        '''))

        def follow(path):
            wait_for(lambda: execute(sid, '''
                const link = [...document.links].find(a => a.pathname === arguments[0]);
                if (!link) return false;
                link.click();
                return true;
            ''', path))
            wait_for(lambda: execute(sid, 'return location.pathname;') == path)

        for route, label, evidence in [
            ('packages', 'Preview updates', 'Ubuntu 24.04'),
            ('reboot', 'Review reboot', 'SSH verified during review'),
        ]:
            if route == 'packages':
                follow('/automation')
                follow('/automation/packages')
            else:
                origin = execute(sid, 'return location.origin;')
                host_id = inventory['hosts'][0]['id']
                api('POST', f'/session/{sid}/url',
                    {'url': f'{origin}/automation/reboot?host={host_id}'})
            wait_for(lambda: execute(sid, '''
                return document.querySelector('ul[aria-label="Selected hosts"]')?.innerText.trim()
                    === 'New fixture';
            '''))
            execute(sid, 'arguments[0].click();', button(sid, label))
            try:
                wait_for(lambda: evidence in read_page(sid) and
                         ('· Previewed' if route == 'packages' else '· Reviewed') in read_page(sid), 240)
            except TimeoutError:
                print(read_page(sid)[-1200:], flush=True)
                raise
            print(f'Installed {route} review returned a plan for the selected guest.', flush=True)
    finally:
        api('DELETE', f'/session/{sid}')


first_host = os.environ.get('ADMIN_TOWER_REHEARSAL_MODE') == 'first-host'
if not first_host:
    write_inventory()
with subprocess.Popen(['WebKitWebDriver', '--host=127.0.0.1', f'--port={DRIVER_PORT}']) as driver:
    try:
        wait_for(driver_ready)
        if first_host:
            rehearse_first_host()
        else:
            rehearse()
    finally:
        driver.terminate()
