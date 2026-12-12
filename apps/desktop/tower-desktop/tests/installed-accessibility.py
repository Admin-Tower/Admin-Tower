"""Orca speech transcript checks in an isolated installed WebKit session."""
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.request

root = Path(os.environ['XDG_DATA_HOME']) / 'io.github.admintower.desktop'
speech = Path('/tmp/orca-debug')
host_id = 'e0d00a51-8ec2-4c36-ab65-d8713bad8ea5'


def api(method, path, body=None):
    request = urllib.request.Request('http://127.0.0.1:4444' + path,
                                     json.dumps(body).encode() if body is not None else None,
                                     {'Content-Type': 'application/json'}, method=method)
    with urllib.request.urlopen(request, timeout=30) as reply:
        return json.load(reply)['value']


def wait(check, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(0.25)
    raise RuntimeError('Timed out waiting for ' + str(check))


def script(source, *args):
    return api('POST', '/session/' + sid + '/execute/sync', {'script': source, 'args': list(args)})


def speak(selector, phrase):
    wait(lambda: script('return !!document.querySelector(arguments[0])', selector))
    subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', 'Admin-Tower', 'windowfocus', '--sync'], check=True)
    time.sleep(1)
    offset = speech.stat().st_size
    script('document.querySelector(arguments[0]).focus()', selector)
    wait(lambda: script('return document.activeElement === document.querySelector(arguments[0])', selector))
    time.sleep(1.5)
    def utterance():
        with speech.open('rb') as stream:
            stream.seek(offset)
            return any('SPEECH OUTPUT:' in line and phrase.lower() in line.lower()
                       for line in stream.read().decode(errors='replace').splitlines())
    if not utterance():
        subprocess.run(['xdotool', 'key', 'shift+Tab'], check=True)
        time.sleep(1)
        subprocess.run(['xdotool', 'key', 'Tab'], check=True)
        time.sleep(1)
        script('document.querySelector(arguments[0]).focus()', selector)
    wait(utterance, 10)
    print('Orca announced', phrase, flush=True)


def open_page(route):
    origin = script('return location.origin')
    api('POST', '/session/' + sid + '/url', {'url': origin + route})


def session():
    return api('POST', '/session', {'capabilities': {'alwaysMatch': {
        'webkitgtk:browserOptions': {'binary': '/usr/bin/tower-desktop'}}}})['sessionId']


def seed():
    host = {'id': host_id, 'settings': {'name': 'Orca fixture', 'address': '127.0.0.1',
            'username': 'fixture', 'port': 1, 'authentication': {'kind': 'keyFile', 'filename': 'fixture'}}}
    boot = '525b5b19-dec2-4268-a8bc-4fa30499fd16'
    for name, value in {
        'hosts': {'version': 2, 'groups': [], 'hosts': [host]},
        'reboots': {'id': boot, 'recordVersion': 1, 'phase': 'review', 'targetLabel': 'Orca fixture',
                    'active': False, 'stopRequested': False, 'results': [{'host': host, 'state': 'ready',
                    'message': 'Disposable review', 'bootId': boot, 'rebootRequired': True,
                    'plan': {'os': 'Ubuntu 24.04', 'bootId': boot, 'requestedBy': [], 'failedServices': [],
                             'createdAt': int(time.time()), 'sshStartup': 'ssh.service'}}]},
        'release-upgrade': {'id': host_id, 'state': 'unknown', 'message': 'Disposable recovery',
                            'current': 'Ubuntu 24.04', 'target': '26.04 LTS', 'approvedAt': 0, 'host': host},
    }.items():
        with os.fdopen(os.open(root / (name + '.json'), os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), 'w') as stream:
            json.dump(value, stream)


def ready():
    try:
        return api('GET', '/status')['ready']
    except OSError:
        return False


with subprocess.Popen(['WebKitWebDriver', '--host=127.0.0.1', '--port=4444']) as driver:
    try:
        wait(ready)
        sid = session()
        wait(lambda: 'Set up your first host' in script('return document.body?.innerText || ""'))
        script('''[...document.querySelectorAll("button")].find(b => b.textContent.trim() === "Add host").id="fixture-add"''')
        speak('#fixture-add', 'Add host')
        api('DELETE', '/session/' + sid)
        time.sleep(2)
        seed()
        sid = session()
        open_page('/hosts')
        speak('input[aria-label^="Select Orca fixture"]', 'Select Orca fixture')
        open_page('/automation/reboot?host=' + host_id)
        speak('footer input[type=checkbox]', 'temporarily go offline')
        open_page('/automation/upgrade-readiness')
        speak('#verify-restored-host', 'Verify restored host')
        script('document.querySelector("#verify-restored-host").click()')
        speak('#release-recovery-prompt ~ button', 'Verify and close upgrade')
        speak('#release-recovery-prompt ~ button + button', 'Cancel recovery review')
        api('DELETE', '/session/' + sid)
    finally:
        driver.terminate()
