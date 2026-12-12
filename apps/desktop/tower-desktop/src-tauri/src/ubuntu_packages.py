"""Fixed Ubuntu APT workflow, transported by Ansible; no caller-supplied commands.

Preview changes package indexes and writes a root-owned plan. Apply starts a
systemd service, so loss of the controller cannot kill a dpkg transaction.
"""
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import shlex
import subprocess
import sys
import tempfile
import time
import uuid
from urllib.parse import urlsplit

ROOT = Path('/var/lib/admin-tower/package-updates')
TTL = 900
TERMINAL = {'successful', 'failed'}


def identity_token(identifier):
    machine = Path('/etc/machine-id').read_text().strip()
    if len(machine) != 32 or any(c not in '0123456789abcdef' for c in machine) or not int(machine, 16):
        raise RuntimeError('Recovery review required. Cannot verify the server identity.')
    return hashlib.sha256((identifier + ':' + machine).encode()).hexdigest()


def recovery_review():
    return {'state': 'unknown', 'recoveryRequired': True,
            'message': 'Recovery review required. The server identity or remote record could not be verified. Check the original host and restore history before any retry.'}


def command(args):
    print('$ ' + shlex.join(args), flush=True)
    # Leave time for the solver inside the controller's 300-second preview deadline.
    limit = 210 if args[0] == '/usr/bin/apt-get' and args[-1] == 'update' else 120
    # A temporary file avoids pipe deadlocks and permits a strict command timeout.
    with tempfile.TemporaryFile() as output:
        with subprocess.Popen(args, stdout=output, stderr=subprocess.STDOUT) as process:
            started, offset, captured = time.monotonic(), 0, bytearray()
            while True:
                finished = process.poll() is not None
                if not finished and time.monotonic() - started > limit:
                    process.kill()
                    raise RuntimeError('Command timed out: ' + args[0])
                chunk = os.pread(output.fileno(), 65536, offset)
                if chunk:
                    offset += len(chunk)
                    captured.extend(chunk)
                    del captured[:-1024 * 1024]
                    print(chunk.decode('utf-8', errors='replace'), end='', flush=True)
                elif finished:
                    break
                else:
                    time.sleep(0.1)
            result = captured.decode('utf-8', errors='replace').strip()
            if process.returncode:
                raise RuntimeError(result[-8000:] or 'Command failed: ' + args[0])
            return result


def private_directory(path):
    if not path.exists():
        private_directory(path.parent)
        path.mkdir(mode=0o700)
    info = path.lstat()
    if path.is_symlink() or not path.is_dir() or info.st_uid != 0 or info.st_mode & 0o022:
        raise RuntimeError('Unsafe root-owned job directory: ' + str(path))


def write_json(path, value):
    fd, temporary = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, 'w') as output:
            json.dump(value, output)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temporary, path)
        directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def failed_services():
    return sorted(line.split()[0] for line in command([
        '/usr/bin/systemctl', '--failed', '--plain', '--no-legend', '--no-pager'
    ]).splitlines() if line.strip())


def preflight():
    release = dict(line.strip().split('=', 1) for line in
                   Path('/etc/os-release').read_text().splitlines() if '=' in line)
    distro = release.get('ID', '').strip('"')
    version = release.get('VERSION_ID', '').strip('"')
    if distro != 'ubuntu' and not (distro == 'debian' and version in {'12', '13'}):
        raise RuntimeError('Package maintenance requires Ubuntu or Debian 12/13.')
    if not Path('/run/systemd/system').is_dir():
        raise RuntimeError('A running systemd system is required.')
    for path in ('/', '/var', '/boot'):
        if shutil.disk_usage(path).free < (200 if path == '/boot' else 1024) * 1024**2:
            raise RuntimeError('Insufficient free space on ' + path)
    check_database()
    return release.get('PRETTY_NAME', distro).strip('"')


def check_database():
    audit = command(['/usr/bin/dpkg', '--audit'])
    if audit.strip():
        raise RuntimeError('dpkg --audit reported package database problems. Review the audit output in the live log.')


def excluded(name):
    # Kernel, boot loader and firmware maintenance is a separate task.
    name = name.split(':')[0]
    return name.startswith(('linux-', 'ubuntu-kernel-', 'grub-', 'grub2-', 'shim', 'systemd-boot', 'fwupd')) or name.endswith('-dkms') or name in {
        'dkms',
        'intel-microcode', 'amd64-microcode', 'flash-kernel', 'initramfs-tools',
        'initramfs-tools-core', 'initramfs-tools-bin', 'dracut', 'dracut-core',
    }


def changes(cache, held=None):
    import apt_pkg
    if cache.dpkg_journal_dirty:
        raise RuntimeError('The package database contains an unfinished transaction. No packages changed.')
    if cache.broken_count:
        raise RuntimeError('Installed packages have broken dependencies. APT found ' + str(cache.broken_count) + ' broken packages.')
    if held is None:
        held = set(command(['/usr/bin/apt-mark', 'showhold']).splitlines())
    cache.upgrade(dist_upgrade=False)
    for package in cache.get_changes():
        if excluded(package.name) or package.name in held or package.fullname in held:
            package.mark_keep()
    if cache.broken_count:
        broken = ', '.join(sorted(package.fullname for package in cache if package.is_inst_broken))
        raise RuntimeError('The update plan conflicts with deferred or held packages: ' + broken + '. No packages changed.')
    result = []
    for package in cache.get_changes():
        if (not package.installed or not package.candidate or not package.marked_upgrade
                or package.marked_delete or excluded(package.name)
                or package.name in held or package.fullname in held
                or apt_pkg.version_compare(package.candidate.version, package.installed.version) <= 0):
            raise RuntimeError('The plan would install, remove, downgrade or change an excluded package.')
        if not any(origin.trusted for origin in package.candidate.origins):
            raise RuntimeError('Unauthenticated package candidate: ' + package.name)
        result.append({'name': package.fullname, 'fromVersion': package.installed.version,
                       'toVersion': package.candidate.version})
    return sorted(result, key=lambda package: package['name'])


def deferred_updates(cache, held):
    details = {}
    for package in cache:
        phased = getattr(package, 'phasing_applied', False)
        if package.marked_upgrade or not (package.is_upgradable or phased):
            continue
        if package.name in held or package.fullname in held:
            reason = 'held'
        elif excluded(package.name):
            reason = 'protected'
        elif phased:
            reason = 'phased'
        else:
            reason = 'dependencies'
        details[package.fullname] = reason
    return details


def security_origins(cache, packages):
    details = {}
    for package in packages:
        origins = cache[package['name']].candidate.origins
        known = [origin.archive for origin in origins if origin.trusted and origin.archive]
        if known:
            details[package['name']] = 'security' if any(archive.endswith('-security') for archive in known) else 'standard'
    return details


def digest(plan):
    return hashlib.sha256(json.dumps(plan, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def space_for(cache):
    required = max(cache.required_space, 0) + cache.required_download + 1024**3
    for path in ('/', '/var'):
        if shutil.disk_usage(path).free < required:
            raise RuntimeError('Insufficient space for downloads and installation on ' + path)


def lock_owner(info):
    # Compare the exact open inode. Never read a command line or change a lock.
    try:
        device = (os.major(info.st_dev), os.minor(info.st_dev), info.st_ino)
        with Path('/proc/locks').open() as locks:
            for line in locks:
                fields = line.split()
                if len(fields) < 6 or fields[1] not in ('POSIX', 'FLOCK') or not fields[4].isdigit():
                    continue
                major, minor, inode = fields[5].split(':')
                if (int(major, 16), int(minor, 16), int(inode)) != device:
                    continue
                pid = int(fields[4])
                name = (Path('/proc') / str(pid) / 'comm').read_text().strip()
                if re.fullmatch(r'[A-Za-z0-9._+-]{1,32}', name):
                    return f'{name} (PID {pid})'
                return f'PID {pid}'
    except (OSError, ValueError):
        pass
    return 'owner unavailable'


def check_package_locks():
    name = 'Admin-Tower package maintenance'
    try:
        with (ROOT / 'update.lock').open('a') as lock:
            info = os.fstat(lock.fileno())
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            for name in ['/var/lib/dpkg/lock-frontend', '/var/lib/dpkg/lock',
                         '/var/lib/apt/lists/lock', '/var/cache/apt/archives/lock']:
                try:
                    with open(name, 'a') as package_lock:
                        info = os.fstat(package_lock.fileno())
                        fcntl.lockf(package_lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except FileNotFoundError:
                    if name != '/var/cache/apt/archives/lock' or Path(name).parent.exists():
                        raise
    except BlockingIOError as error:
        raise RuntimeError(f'Package maintenance is running ({name}), {lock_owner(info)}. Wait for it to finish, then preview again.') from error


def repository_failure(text):
    # Extract only failing authorities. Ignore successful sources, paths and credentials.
    sources = set()
    for match in re.finditer(
            r"""^\s*(?:W: GPG error:|[EW]: (?:Failed to fetch|The repository)|Err:\d+)\s+['"]?(https?://[^\s'"]+)""",
            text, re.MULTILINE):
        try:
            host = urlsplit(match.group(1)).hostname
        except ValueError:
            continue
        if host and len(host) <= 253 and all(
                re.fullmatch(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?', label)
                for label in host.split('.')):
            sources.add(host)
    names = ', '.join(sorted(sources)[:8]) or 'source unavailable'
    text = re.sub(r'https?://\S+', '', text)
    if re.search(r'NO_PUBKEY|missing key|EXPKEYSIG|BADSIG|signature|not signed|signing key', text, re.I):
        return (f'APT could not verify a repository signature ({names}). '
                'Check the repository vendor’s signing-key and keyring instructions, then preview again.')
    for pattern, reason, action in [
        ('resolv(?:e|ing)|name resolution', 'DNS failure', 'Check the host resolver and mirror hostname'),
        ('certificate|TLS|SSL', 'TLS verification failure', 'Check the certificate chain and host clock'),
        (r'\b(?:401|403)\b|unauthorized|forbidden', 'access denied', 'Check repository access and subscription status'),
        (r'\b404\b|does not have a Release file', 'release unavailable', 'Check the configured distribution and repository path'),
        ('hash sum mismatch|unexpected size', 'index integrity failure', 'Wait for mirror synchronization'),
        ('timed out|timeout|connect|network is unreachable', 'connection failure', 'Check network access to the mirror'),
    ]:
        if re.search(pattern, text, re.I):
            return f'APT repository {reason} ({names}). {action}, then preview again.'
    return f'APT repository refresh failed ({names}). Review the configured sources and preview again.'


def refresh_indexes():
    try:
        command(['/usr/bin/apt-get', '-o', 'APT::Update::Error-Mode=any', 'update'])
    except RuntimeError as error:
        if str(error) == 'Command timed out: /usr/bin/apt-get':
            raise RuntimeError('APT index refresh exceeded the time limit. Check mirror speed and host load, then preview again.') from error
        raise RuntimeError(repository_failure(str(error))) from error


def kernel_changes(cache, held):
    import apt_pkg
    pattern = re.compile(r'^linux-(?:image|modules|headers|generic|virtual|lowlatency|tools|cloud-tools|libc-dev|hwe-\d+\.\d+-headers)(?:-|$)')
    cache.clear()
    for package in cache:
        if (package.is_upgradable and pattern.match(package.name) and not re.search(r'-\d+\.\d+\.\d+-\d+', package.name)
                and re.match(r'^linux-(?:image-|generic(?:-|$)|virtual(?:-|$)|lowlatency(?:-|$))', package.name)):
            if package.name not in held and package.fullname not in held:
                package.mark_install(auto_fix=True, auto_inst=True, from_user=False)
    if cache.broken_count or cache.dpkg_journal_dirty:
        raise RuntimeError('Kernel candidates have unresolved dependencies or dpkg needs repair.')
    result = []
    for package in cache.get_changes():
        if (not pattern.match(package.name) or package.marked_delete or not package.candidate
                or package.name in held or package.fullname in held
                or (package.installed and apt_pkg.version_compare(package.candidate.version, package.installed.version) <= 0)
                or not any(origin.trusted for origin in package.candidate.origins)):
            raise RuntimeError('Kernel review cannot include this package change: ' + package.name)
        result.append({'name': package.fullname, 'fromVersion': package.installed.version if package.installed else '',
                       'toVersion': package.candidate.version})
    return sorted(result, key=lambda package: package['name'])


def kernel_track(packages):
    running = os.uname().release
    release = re.compile(r'(\d+\.\d+\.\d+-\d+)-(generic|lowlatency|virtual)')
    current = release.fullmatch(running)
    if not current:
        raise RuntimeError('Cannot establish a supported Ubuntu kernel flavor from the running kernel.')
    targets = [p['name'].split(':')[0].removeprefix('linux-image-')
               for p in packages if re.match(r'^linux-image-\d', p['name'])]
    if not packages:
        return {'kernelFlavor': current[2], 'bootTarget': None, 'runningKernel': running}
    target = release.fullmatch(targets[0]) if len(targets) == 1 else None
    def version(match):
        return tuple(int(part) for part in re.split('[.-]', match[1]))
    if not target or target[2] != current[2] or version(target) <= version(current):
        raise RuntimeError('Expected one new boot entry matching the running Ubuntu kernel flavor.')
    return {'kernelFlavor': current[2], 'bootTarget': target[0], 'runningKernel': running}


def fallback_capacity(running, free_mib, boot=Path('/boot')):
    image, initrd = 'vmlinuz-' + running, 'initrd.img-' + running
    sizes = []
    for name in (image, initrd):
        artifact = boot / name
        if not artifact.is_file() or artifact.is_symlink() or artifact.stat().st_size == 0:
            raise RuntimeError('Running kernel fallback image or initramfs is missing.')
        sizes.append(artifact.stat().st_size)
    config = boot / 'grub/grub.cfg'
    if not config.is_file():
        raise RuntimeError('Cannot verify a GRUB fallback entry for the running kernel.')
    # Require both artifacts in one normal menu entry, never in separate stanzas.
    entries = re.split(r'(?m)^[ \t]*menuentry[ \t]+', config.read_text(errors='replace'))[1:]
    def matches(entry):
        body = re.split(r'(?m)^[ \t]*}', entry, maxsplit=1)[0]
        if running not in entry.split('\n', 1)[0] or 'recovery' in body.lower():
            return False
        return all(re.search(r'(?m)^[ \t]*' + cmd + r'(?:efi)?[ \t]+/(?:boot/)?' +
                             re.escape(name) + r'(?=\s|$)', body)
                   for cmd, name in [('linux', image), ('initrd', initrd)])
    if not any(matches(entry) for entry in entries):
        raise RuntimeError('Cannot verify a GRUB fallback entry for the running kernel.')
    # Allow for a new image and temporary initramfs generation, retaining the current pair.
    required = max(512, (2 * sum(sizes) + 2**20 - 1) // 2**20 + 128)
    if free_mib < required:
        raise RuntimeError(f'Preserving the running kernel requires at least {required} MiB free in /boot.')
    return required


def kernel_preflight():
    if not any(line.strip().replace('"', '') == 'ID=ubuntu' for line in Path('/etc/os-release').read_text().splitlines()):
        raise RuntimeError('Standalone kernel updates require Ubuntu.')
    free = shutil.disk_usage('/boot').free // (1024 * 1024)
    if free < 512:
        raise RuntimeError('Standalone kernel updates require at least 512 MiB free in /boot.')
    return free


def dependency_review(cache, held):
    if cache.dpkg_journal_dirty or cache.broken_count:
        raise RuntimeError('Review the package database before simulating dependency changes.')
    cache.upgrade(dist_upgrade=True)
    if cache.broken_count:
        raise RuntimeError('APT could not resolve the proposed dependency changes.')
    rows = []
    for package in cache.get_changes():
        removing = package.marked_delete
        protected = (excluded(package.name) or package.name in held or package.fullname in held
                     or package.essential or getattr(package, 'important', False))
        rows.append({'name': package.fullname, 'protected': bool(protected),
                     'action': 'remove' if removing else 'install' if not package.installed else 'replace',
                     'fromVersion': package.installed.version if package.installed else '',
                     'toVersion': '' if removing else package.candidate.version})
    return sorted(rows, key=lambda row: row['name'])


def preview(directory, kernel=False, dependencies=False):
    import apt
    import apt_pkg
    check_package_locks()
    os_name = preflight()
    boot_free = kernel_preflight() if kernel else None
    # Errors from any repository abort the preview rather than using stale indexes.
    refresh_indexes()
    with apt_pkg.SystemLock():
        cache = apt.Cache()
        held = set(command(['/usr/bin/apt-mark', 'showhold']).splitlines())
        if dependencies:
            simulation = dependency_review(cache, held)
            packages, deferred, security = [], {}, {}
        else:
            packages = kernel_changes(cache, held) if kernel else changes(cache, held)
            deferred = {} if kernel else deferred_updates(cache, held)
            security = security_origins(cache, packages)
            space_for(cache)
        plan = {'identityToken': identity_token(directory.name), 'packages': packages, 'os': os_name, 'createdAt': int(time.time()),
                'failedServices': failed_services(),
                'deferred': sorted(deferred), 'deferredReasons': deferred, 'packageOrigins': security}
        if dependencies:
            plan['dependencyReview'] = simulation
        if kernel:
            plan['kernel'] = True
            plan['bootFreeMiB'] = boot_free
            plan.update(kernel_track(packages))
            if packages:
                plan['bootRequiredMiB'] = fallback_capacity(plan['runningKernel'], boot_free)
    result = {'state': 'ready', 'plan': plan, 'digest': digest(plan),
              'rebootRequired': Path('/var/run/reboot-required').exists(),
              'message': 'Preview ready. Package indexes refreshed; no packages installed.'}
    write_json(directory / 'preview.json', result)
    return result


def validate_plan(review, expected_digest):
    if 'dependencyReview' in review['plan']:
        raise RuntimeError('Dependency simulations cannot be installed.')
    if review['digest'] != expected_digest or digest(review['plan']) != expected_digest:
        raise RuntimeError('Preview changed. Create and review a new preview.')
    age = time.time() - review['plan']['createdAt']
    if not 0 <= age <= TTL:
        raise RuntimeError('Preview expired. Create and review a new preview.')


def unit_name(identifier):
    return 'admin-tower-apt-' + identifier + '.service'


def matches_review(directory, expected_digest):
    try:
        review = json.loads((directory / 'preview.json').read_text())
        plan = review['plan']
        return (digest(plan) == expected_digest == review['digest']
                and plan.get('identityToken') == identity_token(directory.name))
    except (OSError, ValueError, KeyError, TypeError, AttributeError, RuntimeError):
        return False


def recorded_status(directory, identifier):
    path = directory / 'result.json'
    if not path.exists():
        # The caller holds launch.lock. Retire the reviewed run before reporting
        # failure, so a delayed original launch cannot install after this reply.
        result = recovery_review()
        write_json(path, result)
        return result
    result = json.loads(path.read_text())
    if result.get('recoveryRequired'):
        return recovery_review()
    if result['state'] not in TERMINAL:
        # A dead service or reboot without a terminal record is never success.
        active = command(['/usr/bin/systemctl', 'show', unit_name(identifier), '--property=ActiveState', '--value'])
        if active not in ('active', 'activating', 'reloading'):
            result = {**result, 'state': 'unknown', 'message': 'The update has no terminal result. Inspect the host before further maintenance.'}
    return result


def status(directory, identifier, expected_digest):
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if not (directory / 'result.json').exists():
            return recorded_status(directory, identifier)
        if not matches_review(directory, expected_digest):
            return recovery_review()
        return recorded_status(directory, identifier)


def launch(directory, identifier, expected_digest):
    # Per-run launch lock gives at-most-once dispatch, even across controllers.
    with (directory / 'launch.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if not matches_review(directory, expected_digest):
            return recovery_review()
        if (directory / 'result.json').exists():
            return recorded_status(directory, identifier)
        review = json.loads((directory / 'preview.json').read_text())
        try:
            validate_plan(review, expected_digest)
            check_package_locks()
        except Exception as error:
            result = {'state': 'failed', 'message': str(error)}
            write_json(directory / 'result.json', result)
            return result
        worker = directory / 'worker.py'
        worker.write_text(Path(__file__).read_text())
        worker.chmod(0o600)
        write_json(directory / 'result.json', {'state': 'running', 'message': 'Starting package updates.'})
        try:
            command(['/usr/bin/systemd-run', '--quiet', '--unit=' + unit_name(identifier),
                     '--property=Type=exec', '--property=TimeoutStopSec=infinity',
                     '--property=StandardOutput=append:' + str(directory / 'operation.log'),
                     '--property=StandardError=append:' + str(directory / 'operation.log'),
                     '/usr/bin/python3', str(worker), 'worker', identifier, expected_digest])
        except Exception:
            # Dispatch may have reached systemd even if the response was lost.
            return {'state': 'unknown', 'message': 'Launch could not be confirmed. Refresh status; do not rerun APT manually.'}
        return {'state': 'running', 'message': 'Updating packages on the server.'}


def installed_versions(cache, packages):
    versions = {}
    for package in packages:
        name = package['name']
        try:
            installed = cache[name].installed
        except KeyError:
            installed = None
        versions[name] = installed.version if installed else None
    return versions


def worker(directory, expected_digest):
    import apt
    import apt_pkg
    evidence = {}
    try:
        with (ROOT / 'update.lock').open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            if not matches_review(directory, expected_digest):
                write_json(directory / 'result.json', recovery_review())
                return
            review = json.loads((directory / 'preview.json').read_text())
            validate_plan(review, expected_digest)
            preflight()
            kernel = review['plan'].get('kernel') is True
            if kernel:
                boot_free = kernel_preflight()
            # Keep the APT frontend lock from revalidation through commit. Nested
            # python-apt SystemLock instances are reference counted by libapt.
            with apt_pkg.SystemLock():
                cache = apt.Cache()
                proposed = kernel_changes(cache, set(command(['/usr/bin/apt-mark', 'showhold']).splitlines())) if kernel else changes(cache)
                if kernel and any(review['plan'].get(key) != value for key, value in kernel_track(proposed).items()):
                    raise RuntimeError('Kernel track or expected boot entry changed. Preview again.')
                if kernel:
                    required = fallback_capacity(review['plan']['runningKernel'], boot_free)
                    if review['plan'].get('bootRequiredMiB') != required:
                        raise RuntimeError('Fallback capacity changed. Preview again.')
                if proposed != review['plan']['packages']:
                    raise RuntimeError('Package state changed since preview. No packages installed; preview again.')
                space_for(cache)
                apt_pkg.config.clear('Dpkg::Options')
                apt_pkg.config.set('Dpkg::Options::', '--force-confdef')
                apt_pkg.config.set('Dpkg::Options::', '--force-confold')
                os.environ.update(DEBIAN_FRONTEND='noninteractive', NEEDRESTART_MODE='l', UCF_FORCE_CONFFOLD='1')
                print('APT: installing approved versions: ' + ', '.join(p['name'] + '=' + p['toVersion'] for p in review['plan']['packages']), flush=True)
                if review['plan']['packages']:
                    archives = Path(apt_pkg.config.find_dir('Dir::Cache::archives'))
                    if not archives.is_absolute():
                        raise RuntimeError('APT archive directory is not configured.')
                    archives.mkdir(mode=0o755, parents=True, exist_ok=True)
                    # Minimal cloud images can omit both cache directories.
                    partial = archives / 'partial'
                    try:
                        partial.mkdir(mode=0o700)
                    except FileExistsError:
                        if partial.is_symlink() or not partial.is_dir():
                            raise RuntimeError('Invalid APT partial archive directory.')
                    else:
                        import pwd
                        os.chown(partial, pwd.getpwnam('_apt').pw_uid, 0, follow_symlinks=False)
                    if not cache.commit(allow_unauthenticated=False):
                        raise RuntimeError('APT did not complete successfully.')
                cache.open()
                packages = review['plan']['packages']
                versions = installed_versions(cache, packages)
                evidence['installedVersions'] = versions
                mismatches = [p['name'] for p in packages if versions[p['name']] != p['toVersion']]
                if mismatches:
                    raise RuntimeError('Installed versions differ from the approved plan for ' + ', '.join(mismatches))
            audit = command(['/usr/bin/dpkg', '--audit'])
            new_failures = sorted(set(failed_services()) - set(review['plan']['failedServices']))
            if audit or new_failures:
                raise RuntimeError('Post-update checks failed: ' + audit + ' ' + ', '.join(new_failures))
            write_json(directory / 'result.json', {
                **evidence, 'state': 'successful', 'rebootRequired': kernel or Path('/var/run/reboot-required').exists(),
                'message': 'Approved versions installed; package database and failed-service checks passed. Application health is not checked.'})
    except Exception as error:
        write_json(directory / 'result.json', {
            **evidence, 'state': 'failed', 'rebootRequired': Path('/var/run/reboot-required').exists(),
            'message': str(error)[:8000] + ' Inspect the host before retrying; packages may have changed.'})


def main():
    os.umask(0o077)
    os.environ.update(PATH='/usr/sbin:/usr/bin:/sbin:/bin', LC_ALL='C.UTF-8')
    if os.geteuid() != 0:
        raise RuntimeError('Root or passwordless sudo is required.')
    action, identifier = sys.argv[1:3]
    if str(uuid.UUID(identifier)) != identifier or action not in {'preview', 'kernel-preview', 'dependency-preview', 'apply', 'status', 'worker'}:
        raise RuntimeError('Invalid package-update request.')
    private_directory(ROOT)
    directory = ROOT / identifier
    if action in {'preview', 'kernel-preview', 'dependency-preview'}:
        directory.mkdir(mode=0o700)  # Never overwrite an existing approved plan.
    private_directory(directory)
    # APT progress goes to a root-owned log, leaving stdout as a JSON protocol.
    with (directory / 'operation.log').open('a', buffering=1) as log, contextlib.redirect_stdout(log), contextlib.redirect_stderr(log):
        try:
            if action in {'preview', 'kernel-preview', 'dependency-preview'}:
                result = preview(directory, action == 'kernel-preview', action == 'dependency-preview')
            elif action == 'apply':
                result = launch(directory, identifier, sys.argv[3])
            elif action == 'worker':
                worker(directory, sys.argv[3])
                print(json.loads((directory / 'result.json').read_text())['message'], flush=True)
                return
            else:
                result = status(directory, identifier, sys.argv[3] if len(sys.argv) > 3 else None)
            print(result.get('message', ''), flush=True)
        except Exception as error:
            print(str(error), flush=True)
            raise
    print(json.dumps(result))


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        action = sys.argv[1] if len(sys.argv) > 1 else ''
        # Transport/status errors cannot establish that installation failed.
        print(json.dumps({'state': 'unknown' if action in {'apply', 'status'} else 'failed',
                          'message': str(error)[:8000]}))
        sys.exit(1)
