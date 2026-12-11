import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("port_scan", Path(__file__).resolve().parents[1] / "src" / "port_scan.py")
scan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(scan)


def report(ports='', extra='', address='192.0.2.1', timedout='false', exit='success'):
    return f'<nmaprun><scaninfo protocol="tcp" services="1-35"/><host timedout="{timedout}"><address addr="{address}"/><ports>{ports}{extra}</ports></host><runstats><finished exit="{exit}"/></runstats></nmaprun>'


def port(number, state='open'):
    return f'<port protocol="tcp" portid="{number}"><state state="{state}"/><service name="ssh" method="table"/></port>'


class PortScanTests(unittest.TestCase):
    def test_scope_is_bounded_and_has_no_scripts_or_version_probes(self):
        argv, total, selection = scan.arguments('192.0.2.1', 'common', 2222)
        self.assertIn('2222', selection.split(','))
        self.assertEqual(total, len(scan.COMMON) + 1)
        self.assertEqual(argv[-1], '192.0.2.1')
        for flag in ['-sT', '--unprivileged', '-Pn', '-n', '--host-timeout', '--max-rate']:
            self.assertIn(flag, argv)
        for flag in ['-sV', '-A', '-sC', '--script', '-sU']:
            self.assertNotIn(flag, argv)
        argv, total, selection = scan.arguments('2001:db8::1', 'full', 22)
        self.assertIn('-6', argv)
        self.assertEqual((total, selection), (65535, '1-65535'))

    def test_rejects_ranges_and_option_injection(self):
        for address in ['-oN/tmp/file', '192.0.2.0/24', '127.0.0.1;id', 'host.example', '127.0.0.1 127.0.0.2']:
            with self.assertRaises(ValueError):
                scan.arguments(address, 'common', 22)
        for mode, ssh in [('scripts', 22), ('common', 0), ('full', 65536)]:
            with self.assertRaises(ValueError):
                scan.arguments('127.0.0.1', mode, ssh)

    def test_counts_open_closed_and_filtered_including_aggregates(self):
        parsed = scan.parse_xml(report(port(22) + port(443, 'filtered'), '<extraports state="closed" count="33"/>'), '192.0.2.1', 35)
        self.assertEqual(parsed['counts'], {'open': 1, 'filtered': 1, 'closed': 33})
        self.assertEqual(parsed['ports'], [{'port': 22, 'service': 'ssh'}])
        self.assertEqual(parsed['filteredPorts'], ['443'])
        parsed = scan.parse_xml(report(extra='<extraports state="filtered" count="35"/>'), '192.0.2.1', 35)
        self.assertEqual(parsed['ports'], [])
        self.assertEqual(parsed['counts']['filtered'], 35)
        self.assertEqual(parsed['filteredPorts'], ['1–35'])

    def test_incomplete_timeout_mismatched_and_duplicate_results_are_not_success(self):
        for xml in [report(port(22)), report(port(22), timedout='true'),
                    report(port(22), address='192.0.2.2'), report(port(22), exit='error'),
                    report(port(22) + port(22)), report(extra='<extraports count="-1"/>')]:
            with self.assertRaises(ValueError):
                scan.parse_xml(xml, '192.0.2.1', 2)

    def test_large_open_set_keeps_counts_and_marks_display_limit(self):
        result = scan.parse_xml(report(''.join(port(i) for i in range(1, 301))), '192.0.2.1', 300)
        self.assertEqual(result['counts']['open'], 300)
        self.assertEqual(len(result['ports']), 256)
        self.assertTrue(result['truncated'])

    def test_filtered_ranges_in_mixed_aggregates(self):
        xml = report(extra='<extraports state="closed" count="32"/><extraports state="filtered" count="3"><extrareasons reason="no-response" count="3" ports="3-4,8"/></extraports>')
        result = scan.parse_xml(xml, '192.0.2.1', 35)
        self.assertEqual(result['filteredPorts'], ['3–4', '8'])
        with self.assertRaises(ValueError):
            scan.parse_xml(report(extra='<extraports state="closed" count="32"/><extraports state="filtered" count="3"/>'), '192.0.2.1', 35)
