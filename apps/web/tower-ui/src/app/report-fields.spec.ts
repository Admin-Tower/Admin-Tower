import { reportMetadata, reportText } from './report-fields';
import { recoveryEvidence, MaintenanceEntry } from './automation/maintenance-entry';
import { rolloutSummary } from './automation/rollout-summary';
import type { PackageRun } from './automation/packages/package-updates.service';

const id = '7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568';

it.each([
  '/home/operator/.ssh/id_ed25519', 'Authorization: Bearer private',
  'https://console.example.net/session?token=private', 'user:password@server',
  'password=multi word secret', 'key\u001b[0m', 'name\u202e', 'line\nsecond',
])('omits sensitive field %j across reports', value => {
  expect(reportText(value)).toBe('[redacted]');
  const metadata = reportMetadata({ hosts: [{ name: value, authentication: { filename: value } }] });
  expect(metadata).toEqual({ hosts: [{ name: '[redacted]' }] });
  const recovery = recoveryEvidence({ id, action: 'packages', state: value, message: value,
    snapshot: { transitions: [{ state: value }], checks: { baseline: value } } } as unknown as MaintenanceEntry);
  const summary = rolloutSummary('packages', { id, results: [{ host: { id: value }, state: value,
    logs: value, healthOutcomes: { baseline: value } }] } as unknown as PackageRun);
  expect(JSON.stringify([recovery, summary])).not.toContain(JSON.stringify(value).slice(1, -1));
});

it('preserves ordinary version labels and IPv6 values', () => {
  for (const text of ['Ubuntu 24.04.1 LTS', '2001:db8::1', 'Linux 6.8.0 x86_64']) expect(reportText(text)).toBe(text);
});
