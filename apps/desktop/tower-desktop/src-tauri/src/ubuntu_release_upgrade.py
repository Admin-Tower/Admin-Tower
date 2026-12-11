"""Root-owned single-host Ubuntu release upgrade job."""
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import time
import uuid

# The desktop bundles the established readiness and reboot helpers with this job.
ROOT = Path('/var/lib/admin-tower/release-upgrades')


def command(*args, timeout=30):
    result = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                            text=True, timeout=timeout, check=False)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout)[-2000:] or f'{args[0]} failed')
    return result.stdout.strip()


def boot_id():
    return Path('/proc/sys/kernel/random/boot_id').read_text().strip()


def tail(path, limit):
    if not path.is_file():
        return ''
    with path.open('rb') as stream:
        stream.seek(max(0, os.fstat(stream.fileno()).st_size - limit))
        return stream.read(limit).decode(errors='replace')


def unit(identifier):
    return f'admin-tower-release-{identifier}.service'


def status(directory, identifier, expected):
    record_path = directory / 'result.json'
    reboot.private_directory(directory)
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if not record_path.exists():
            retired = {'state': 'failed', 'message': 'No upgrade was submitted. This approval has been retired.'}
            reboot.record(record_path, retired)
            return retired
        result = json.loads(record_path.read_text())
    if result['state'] == 'rebooting':
        if boot_id() == result['bootId']:
            return result
        os_release = platform.freedesktop_os_release()
        if os_release.get('ID') != 'ubuntu' or os_release.get('VERSION_ID') != expected:
            return {'state': 'failed', 'message': 'The host returned on an unexpected Ubuntu release.'}
        if command('/usr/bin/dpkg', '--audit'):
            return {'state': 'failed', 'message': 'The package database needs attention after reboot.'}
        if Path('/run/reboot-required').exists():
            return {'state': 'failed', 'message': 'Ubuntu still reports a pending reboot.'}
        system = subprocess.run(['/usr/bin/systemctl', 'is-system-running'],
                                capture_output=True, text=True, timeout=10).stdout.strip()
        if system in ('initializing', 'starting'):
            return result
        if system != 'running':
            return {'state': 'failed', 'message': 'The upgraded host did not reach a healthy systemd state.'}
        reboot.ssh_startup()
        return {'state': 'successful', 'message': f'Ubuntu {expected} verified after reboot.'}
    if result['state'] == 'upgrading':
        state = command('/usr/bin/systemctl', 'show', unit(identifier), '-p', 'ActiveState', '--value')
        if state not in ('active', 'activating'):
            return {'state': 'unknown', 'message': 'The upgrader ended without a durable result. Check the recovery console.'}
        if (directory / 'installer-started').exists():
            return {'state': 'upgrading', 'message': 'Ubuntu is downloading or installing the target release.'}
    return result


def launch(directory, identifier, current, target, approved_at, source):
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        path = directory / 'result.json'
        if path.exists():
            return {'state': 'unknown', 'message': 'This upgrade was already submitted. Refresh its status.'}
        worker_path = directory / 'worker.py'
        worker_path.write_text(source)
        reboot.record(path, {'state': 'upgrading', 'message': 'Starting the Ubuntu release upgrader.'})
        command('/usr/bin/systemd-run', '--quiet', '--unit=' + unit(identifier),
                '--property=Type=exec', '--property=TimeoutStopSec=infinity',
                '--property=StandardOutput=append:' + str(directory / 'operation.log'),
                '--property=StandardError=inherit', '/usr/bin/python3',
                str(worker_path), 'worker', identifier, current, target, str(approved_at))
    return {'state': 'upgrading', 'message': 'Ubuntu release upgrade submitted.'}


def worker(directory, current, target, approved_at):
    path = directory / 'result.json'
    reboot.private_directory(reboot.PACKAGE_ROOT)
    try:
        with (reboot.PACKAGE_ROOT / 'update.lock').open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            if not 0 <= time.time() - approved_at <= 900:
                raise RuntimeError('The upgrade approval expired.')
            reboot.ssh_startup()
            print('Refreshing current Ubuntu package indexes.', flush=True)
            subprocess.run(['/usr/bin/apt-get', '-o', 'APT::Update::Error-Mode=any', 'update'],
                           stdin=subprocess.DEVNULL, timeout=180, check=True)
            report = readiness.assess()
            if (not report['ubuntu'] or report['current'] != current
                    or report['target'] != target or report['issues']):
                raise RuntimeError('Readiness changed: ' + json.dumps(report['issues'])[:2000])
            expected = '.'.join(target.split()[0].split('.')[:2])
            origin_boot = boot_id()
            (directory / 'installer-started').touch()
            print(f'Running Ubuntu release upgrader for {target}.', flush=True)
            subprocess.run(['/usr/bin/do-release-upgrade', '--mode=server',
                            '--frontend=DistUpgradeViewNonInteractive'],
                           stdin=subprocess.DEVNULL, check=True, env={
                               **os.environ, 'UCF_FORCE_CONFFOLD': '1',
                           })
            installed = command('/usr/bin/python3', '-c',
                                'import platform; r=platform.freedesktop_os_release(); print(r["ID"], r["VERSION_ID"])')
            if installed != f'ubuntu {expected}':
                raise RuntimeError('The upgrader exited without installing the approved release.')
            if command('/usr/bin/dpkg', '--audit'):
                raise RuntimeError('The package database reports incomplete configuration.')
            reboot.ssh_startup()
            reboot.record(path, {'state': 'rebooting', 'bootId': origin_boot,
                                 'message': 'Upgrade installed. Waiting for the new boot.'})
            print('Rebooting to verify the installed release.', flush=True)
            command('/usr/bin/systemctl', 'reboot', '--no-block')
    except Exception as error:
        print(str(error), flush=True)
        reboot.record(path, {'state': 'failed', 'message': str(error)[:2000]})


def main():
    os.umask(0o077)
    os.environ.update(PATH='/usr/sbin:/usr/bin:/sbin:/bin', LC_ALL='C', LANG='C',
                      LANGUAGE='C', DEBIAN_FRONTEND='noninteractive', PYTHONUNBUFFERED='1')
    action, identifier, current, target, approved_at = sys.argv[1:6]
    if (os.geteuid() != 0 or str(uuid.UUID(identifier)) != identifier
            or not re.fullmatch(r'[0-9]{2}\.[0-9]{2}(?:\.[0-9]+)?(?: LTS)?', target)):
        raise RuntimeError('Invalid Ubuntu upgrade request.')
    directory = ROOT / identifier
    expected = '.'.join(target.split()[0].split('.')[:2])
    if action == 'status':
        return status(directory, identifier, expected)
    if action == 'logs':
        if (directory / 'installer-started').exists():
            term = tail(Path('/var/log/dist-upgrade/apt-term.log'), 24576)
            if term:
                return {'logs': tail(directory / 'operation.log', 8192) + '\n' + term}
        return {'logs': tail(directory / 'operation.log', 32768)}
    reboot.private_directory(directory)
    if action == 'launch':
        return launch(directory, identifier, current, target, int(approved_at), sys.argv[6])
    if action == 'worker':
        worker(directory, current, target, int(approved_at))
        return None
    raise RuntimeError('Invalid upgrade action.')


if __name__ == '__main__':
    result = main()
    if result is not None:
        print(json.dumps(result), flush=True)
