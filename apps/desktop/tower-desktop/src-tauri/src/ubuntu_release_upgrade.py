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


def system_state():
    return subprocess.run(['/usr/bin/systemctl', 'is-system-running'],
                          capture_output=True, text=True, timeout=10).stdout.strip()


def worker_state(identifier):
    return command('/usr/bin/systemctl', 'show', unit(identifier), '-p', 'ActiveState', '--value')


def machine_id():
    return Path('/etc/machine-id').read_text().strip()


def recover(directory, identifier, current, expected_machine):
    reboot.private_directory(directory)
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if worker_state(identifier) not in ('inactive', 'failed'):
            raise RuntimeError('The upgrade worker has not stopped.')
        if (directory / 'installer-started').exists():
            raise RuntimeError('The host still has the interrupted installer record. Restore the pre-upgrade snapshot first.')
        with reboot.maintenance_locks():
            release = platform.freedesktop_os_release()
            if release.get('ID') != 'ubuntu' or release.get('PRETTY_NAME') != current:
                raise RuntimeError('The host is not running the original Ubuntu release.')
            if expected_machine and machine_id() != expected_machine:
                raise RuntimeError('The restored system identity differs from the original host.')
            if system_state() != 'running' or Path('/run/reboot-required').exists():
                raise RuntimeError('The restored system is not ready. Check systemd and pending reboot status.')
            reboot.ssh_startup()
            result = {'state': 'restored', 'phase': 'restored',
                      'message': f'{current} verified. The interrupted upgrade is closed.'}
            reboot.record(directory / 'result.json', result)
            return result


def status(directory, identifier, expected):
    record_path = directory / 'result.json'
    reboot.private_directory(directory)
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if not record_path.exists():
            return {'state': 'unknown', 'recoveryRequired': True,
                    'message': 'Recovery review required. The host has no record of this upgrade. Verify the original release before closing the run.'}
        result = json.loads(record_path.read_text())
    if result['state'] == 'rebooting':
        if boot_id() == result['bootId']:
            return result
        os_release = platform.freedesktop_os_release()
        if os_release.get('ID') != 'ubuntu' or os_release.get('VERSION_ID') != expected:
            return {'state': 'failed', 'phase': 'booted', 'recoveryRequired': True,
                    'message': 'The host returned on an unexpected Ubuntu release.'}
        if command('/usr/bin/dpkg', '--audit'):
            return {'state': 'failed', 'phase': 'booted', 'recoveryRequired': True,
                    'message': 'The package database needs attention after reboot.'}
        if Path('/run/reboot-required').exists():
            return {'state': 'failed', 'phase': 'booted', 'recoveryRequired': True,
                    'message': 'Ubuntu still reports a pending reboot.'}
        system = system_state()
        if system in ('initializing', 'starting'):
            return result
        if system != 'running':
            return {'state': 'failed', 'phase': 'booted', 'recoveryRequired': True,
                    'message': 'The upgraded host did not reach a healthy systemd state.'}
        try:
            reboot.ssh_startup()
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            return {'state': 'failed', 'phase': 'booted', 'recoveryRequired': True,
                    'message': f'SSH startup verification failed after reboot. {error}'}
        return {'state': 'successful', 'phase': 'verified',
                'message': f'Ubuntu {expected} verified after reboot.'}
    if result['state'] == 'upgrading':
        state = worker_state(identifier)
        installing = (directory / 'installer-started').exists()
        if state not in ('active', 'activating'):
            return {'state': 'unknown', 'phase': 'installer' if installing else 'submitted',
                    'message': 'The upgrader stopped without recording a result. Check the recovery console.'}
        if installing:
            return {'state': 'upgrading', 'phase': 'installer',
                    'message': 'Ubuntu is downloading or installing the target release.'}
    if result['state'] == 'failed' and (directory / 'installer-started').exists():
        return {**result, 'phase': result.get('phase', 'installer'), 'recoveryRequired': True}
    return result


def launch(directory, identifier, current, target, approved_at, source, expected_machine):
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
                str(worker_path), 'worker', identifier, current, target, str(approved_at), expected_machine)
    return {'state': 'upgrading', 'phase': 'submitted', 'message': 'Ubuntu release upgrade submitted.'}


def worker(directory, current, target, approved_at, expected_machine):
    path = directory / 'result.json'
    reboot.private_directory(reboot.PACKAGE_ROOT)
    try:
        with (reboot.PACKAGE_ROOT / 'update.lock').open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            if not 0 <= time.time() - approved_at <= 900:
                raise RuntimeError('The upgrade approval expired.')
            if not expected_machine or machine_id() != expected_machine:
                raise RuntimeError('The remote system identity changed. Check readiness again.')
            reboot.ssh_startup()
            print('Refreshing current Ubuntu package indexes.', flush=True)
            subprocess.run(['/usr/bin/apt-get', '-o', 'APT::Update::Error-Mode=any', 'update'],
                           stdin=subprocess.DEVNULL, timeout=180, check=True)
            report = readiness.assess()
            if report['machineId'] != expected_machine:
                raise RuntimeError('The remote system identity changed. Check readiness again.')
            if not report['ubuntu'] or report['current'] != current or report['target'] != target:
                raise RuntimeError(f'Release changed since approval. Current: {report["current"]}. Offered target: {report["target"] or "unconfirmed"}.')
            if report['issues']:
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
            reboot.record(path, {'state': 'rebooting', 'phase': 'reboot', 'bootId': origin_boot,
                                 'message': 'Upgrade installed. Waiting for the new boot.'})
            print('Rebooting to verify the installed release.', flush=True)
            command('/usr/bin/systemctl', 'reboot', '--no-block')
    except Exception as error:
        print(str(error), flush=True)
        installing = (directory / 'installer-started').exists()
        reboot.record(path, {'state': 'failed', 'phase': 'installer' if installing else 'submitted',
                             'recoveryRequired': installing, 'message': str(error)[:2000]})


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
        if not sys.argv[7] or machine_id() != sys.argv[7]:
            return {'error': 'Recovery review required. The responding system identity could not be verified.'}
        return status(directory, identifier, expected)
    if action == 'recover':
        try:
            return recover(directory, identifier, current, sys.argv[7])
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            return {'error': str(error)[:2000]}
    if action == 'logs':
        if (directory / 'installer-started').exists():
            term = tail(Path('/var/log/dist-upgrade/apt-term.log'), 24576)
            if term:
                return {'logs': tail(directory / 'operation.log', 8192) + '\n' + term}
        return {'logs': tail(directory / 'operation.log', 32768)}
    if action == 'launch' and (not sys.argv[7] or machine_id() != sys.argv[7]):
        return {'error': 'The remote system identity changed. Check readiness again.'}
    reboot.private_directory(directory)
    if action == 'launch':
        return launch(directory, identifier, current, target, int(approved_at), sys.argv[6], sys.argv[7])
    if action == 'worker':
        worker(directory, current, target, int(approved_at), sys.argv[6])
        return None
    raise RuntimeError('Invalid upgrade action.')


if __name__ == '__main__':
    result = main()
    if result is not None:
        print(json.dumps(result), flush=True)
