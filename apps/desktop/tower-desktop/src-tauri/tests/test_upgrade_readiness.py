"""Read-only assessment fixtures. No actual privilege or network calls."""
import importlib.util
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('readiness', Path(__file__).parents[1] / 'src/upgrade_readiness.py')
helper = importlib.util.module_from_spec(spec)
spec.loader.exec_module(helper)


class ReadinessTests(unittest.TestCase):
    def report(self, privileged, low_disk, audit, debian=False):
        def command(path, *args, **kwargs):
            if debian:
                self.assertNotIn('do-release-upgrade', path)
            if path.endswith('/sudo'):
                self.assertEqual(args, ('-n', '--', '/usr/bin/true'))
                return SimpleNamespace(returncode=0 if privileged else 1)
            if path.endswith('/systemctl'):
                return SimpleNamespace(returncode=0, stdout='UnitFileState=enabled\nActiveState=active\nNeedDaemonReload=no')
            if path.endswith('/dpkg') and audit is None:
                raise OSError()
            return SimpleNamespace(returncode=0, stdout=audit if path.endswith('/dpkg') else '')

        release = {'ID': 'debian', 'VERSION_ID': '12'} if debian else {'ID': 'ubuntu'}
        sources = SimpleNamespace(read_main_list=lambda: True, list=[
            SimpleNamespace(uri='https://deb.debian.org/debian', dist='trixie')])
        apt = SimpleNamespace(init=lambda: None, SourceList=lambda: sources)
        with patch.object(helper.platform, 'freedesktop_os_release', return_value=release), \
                patch.object(helper.os, 'geteuid', return_value=1000), patch.object(helper, 'command', command), \
                patch.object(helper.shutil, 'disk_usage', return_value=SimpleNamespace(free=0 if low_disk else 10**12)), \
                patch.object(helper.Path, 'stat', return_value=SimpleNamespace(st_dev=1)), \
                patch.object(helper.Path, 'read_text', return_value='a' * 32), patch.dict('sys.modules', {'apt_pkg': apt if debian else None}):
            return helper.assess()['checks']

    def test_independent_results(self):
        checks = self.report(False, True, 'incomplete')
        self.assertEqual(checks['SSH startup'], 'passed')
        for field in ('free space', 'privilege', 'package state'):
            self.assertEqual(checks[field], 'blocked')
        checks = self.report(True, False, None)
        self.assertEqual(checks['package state'], 'unknown')
        self.assertEqual(checks['free space'], 'passed')
        self.assertEqual(checks['privilege'], 'passed')

    def test_debian_mixed_sources_and_capacity_block_without_release_execution(self):
        checks = self.report(True, True, '', debian=True)
        self.assertEqual(checks['free space'], 'blocked')
        self.assertEqual(checks['APT repositories'], 'blocked')
        self.assertEqual(checks['upgrade target'], 'review-only')
