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
    def report(self, privileged, low_disk, audit):
        def command(path, *args, **kwargs):
            if path.endswith('/sudo'):
                self.assertEqual(args, ('-n', '--', '/usr/bin/true'))
                return SimpleNamespace(returncode=0 if privileged else 1)
            if path.endswith('/systemctl'):
                return SimpleNamespace(returncode=0, stdout='UnitFileState=enabled\nActiveState=active\nNeedDaemonReload=no')
            if path.endswith('/dpkg') and audit is None:
                raise OSError()
            return SimpleNamespace(returncode=0, stdout=audit if path.endswith('/dpkg') else '')

        with patch.object(helper.platform, 'freedesktop_os_release', return_value={'ID': 'ubuntu'}), \
                patch.object(helper.os, 'geteuid', return_value=1000), patch.object(helper, 'command', command), \
                patch.object(helper.shutil, 'disk_usage', return_value=SimpleNamespace(free=0 if low_disk else 10**12)), \
                patch.object(helper.Path, 'stat', return_value=SimpleNamespace(st_dev=1)), \
                patch.object(helper.Path, 'read_text', return_value='a' * 32), patch.dict('sys.modules', {'apt_pkg': None}):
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
