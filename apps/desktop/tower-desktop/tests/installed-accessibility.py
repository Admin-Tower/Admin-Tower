"""Orca speech transcript checks in an isolated installed WebKit session."""
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.request

root = Path(os.environ['XDG_DATA_HOME']) / 'io.github.admintower.desktop'
speech = Path('/tmp/orca-debug')
zoom_session = os.environ.get('CHECK_ZOOM') == '1'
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


def focus_window():
    subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', 'Admin-Tower', 'windowfocus', '--sync'], check=True)


def zoom():
    if not zoom_session:
        return
    focus_window()
    subprocess.run(['xdotool', 'key', 'ctrl+0'], check=True)
    time.sleep(0.6)
    width = script('return innerWidth')
    subprocess.run(['xdotool', 'key', '--delay', '180', *(['ctrl+equal'] * 5)], check=True)
    time.sleep(1)
    actual = script('return innerWidth')
    print('WebKit viewport width', width, '->', actual, flush=True)
    assert abs(actual * 2 - width) <= 2


def reachable(selector, tab=False):
    if not zoom_session:
        return
    wait(lambda: script('return document.querySelector(arguments[0])?.disabled === false', selector))
    if tab:
        time.sleep(1)
        for _ in range(12):
            subprocess.run(['xdotool', 'key', 'Tab'], check=True)
            time.sleep(0.65)
            if script('return document.activeElement===document.querySelector(arguments[0])', selector):
                break
        else:
            raise RuntimeError('Tab did not reach ' + selector)
    wait(lambda: script('''const el=document.querySelector(arguments[0]);
              el.scrollIntoView({block:'center', inline:'nearest'});
              el.focus();
              return document.activeElement===el;''', selector), 5)
    time.sleep(0.6)
    print('Active', script('return document.activeElement.outerHTML.slice(0,100)'),flush=True)
    print('Layout', script('''const el=document.querySelector(arguments[0]),r=el.getBoundingClientRect();
        return [el.textContent.slice(0,40),el.disabled,el===document.activeElement,r.left,r.top,r.right,r.bottom,innerWidth,innerHeight,
        document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)?.tagName];''',selector),flush=True)
    assert script('''const el=document.querySelector(arguments[0]);
        const r=el.getBoundingClientRect();
        return document.activeElement===el && r.left>=0 && r.right<=innerWidth &&
          r.top>=0 && r.bottom<=innerHeight &&
          el.contains(document.elementFromPoint(r.left+r.width/2,r.top+r.height/2));''', selector), selector
    print('Reachable at 200%', selector, flush=True)


def speak(selector, phrase):
    wait(lambda: script('return !!document.querySelector(arguments[0])', selector))
    subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', 'Admin-Tower', 'windowfocus', '--sync'], check=True)
    time.sleep(1)
    if zoom_session:
        return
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
        zoom()
        script('''[...document.querySelectorAll('button')].find(b => b.textContent.trim()==='About Admin Tower').click()''')
        reachable('dialog[open] button')
        script('document.querySelector("dialog[open] button").click()')
        wait(lambda: script('return !document.querySelector("dialog[open]")'))
        api('DELETE', '/session/' + sid)
        time.sleep(2)
        seed()
        sid = session()
        open_page('/hosts')
        speak('input[aria-label^="Select Orca fixture"]', 'Select Orca fixture')
        open_page('/automation/reboot?host=' + host_id)
        speak('footer input[type=checkbox]', 'temporarily go offline')
        zoom()
        reachable('footer input[type=checkbox]')
        if zoom_session:
            subprocess.run(['xdotool', 'key', 'space'], check=True)
            wait(lambda: script('return document.querySelector("footer input[type=checkbox]").checked'))
        reachable('footer button[matbutton="filled"]', tab=True)
        open_page('/automation/upgrade-readiness')
        zoom()
        speak('#verify-restored-host', 'Verify restored host')
        reachable('#verify-restored-host')
        script('document.querySelector("#verify-restored-host").click()')
        speak('#release-recovery-prompt ~ button', 'Verify and close upgrade')
        reachable('#release-recovery-prompt ~ button')
        speak('#release-recovery-prompt ~ button + button', 'Cancel recovery review')
        reachable('#release-recovery-prompt ~ button + button')
        script('document.querySelector("#release-recovery-prompt ~ button + button").click()')
        wait(lambda: script('return document.activeElement.id === "verify-restored-host"'))
        api('DELETE', '/session/' + sid)
    finally:
        driver.terminate()
