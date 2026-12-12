"""Verify that the worker rejects a changed approval before running the installer."""
import importlib.util
import json
from pathlib import Path
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location('ubuntu_release_upgrade',
                                              Path(__file__).parents[1] / 'src/ubuntu_release_upgrade.py')
helper = importlib.util.module_from_spec(spec)
spec.loader.exec_module(helper)


class UpgradeApprovalTests(unittest.TestCase):
    def test_missing_upgrade_record_requires_recovery_review(self):
        with tempfile.TemporaryDirectory() as work, patch.object(
                helper, 'reboot', SimpleNamespace(private_directory=Mock()), create=True):
            result = helper.status(Path(work), 'fixture', '26.04')
            self.assertEqual(result['state'], 'unknown')
            self.assertTrue(result['recoveryRequired'])
            self.assertIn('Recovery review', result['message'])

    def test_worker_stops_when_identity_or_offer_changes(self):
        reviewed = '0123456789abcdef0123456789abcdef'
        original = 'Ubuntu 24.04.5 LTS'
        target = '26.04.1 LTS'
        for observed, offered, message, refreshes in [
            ('a' * 32, target, 'system identity changed', 0),
            (reviewed, '26.04.2 LTS', 'Offered target: 26.04.2 LTS', 1),
        ]:
            with self.subTest(message=message), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                reboot = SimpleNamespace(
                    PACKAGE_ROOT=root,
                    private_directory=Mock(),
                    ssh_startup=Mock(),
                    record=lambda path, value: path.write_text(json.dumps(value)),
                )
                readiness = SimpleNamespace(assess=Mock(return_value={
                    'ubuntu': True, 'current': original, 'target': offered,
                    'machineId': observed, 'issues': [],
                }))
                with patch.object(helper, 'reboot', reboot, create=True), \
                        patch.object(helper, 'readiness', readiness, create=True), \
                        patch.object(helper, 'machine_id', return_value=observed), \
                        patch.object(helper.subprocess, 'run') as command:
                    helper.worker(root, original, target, int(time.time()), reviewed)
                if refreshes:
                    command.assert_called_once()
                    self.assertEqual(command.call_args.args[0][-1], 'update')
                else:
                    command.assert_not_called()
                self.assertFalse((root / 'installer-started').exists())
                outcome = json.loads((root / 'result.json').read_text())
                self.assertEqual(outcome['state'], 'failed')
                self.assertIn(message, outcome['message'])
