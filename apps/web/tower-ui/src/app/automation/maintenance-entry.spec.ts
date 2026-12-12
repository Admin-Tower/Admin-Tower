import { MaintenanceEntry, recoveryEvidence } from './maintenance-entry';

describe('recovery evidence', () => {
  const id = '7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568';
  const record = {
    id, action: 'packages' as const, state: 'unknown', archived: true, archivedAt: 350,
    logs: 'secret terminal output', message: 'secret credential',
    snapshot: {
      name: 'secret host', address: 'secret address', port: 2222, kernel: true,
      approvedAt: 100, username: 'secret user', identityToken: 'secret identity',
      transitions: [{ state: 'launching', at: 101 }, { state: 'secret diagnostic', at: 102 }],
      checks: { baseline: 'passed', postflight: 'secret response' },
    },
  };

  it('exports the requested run with bounded transitions and only recognized checks', () => {
    const evidence = recoveryEvidence(record);
    expect(evidence?.runId).toBe(id);
    expect(evidence?.action).toBe('kernel');
    expect(evidence?.transitions.map(event => event.state)).toEqual(['launching', 'unknown']);
    expect(evidence?.checks).toEqual({ baseline: 'passed', postflight: null });
    expect(JSON.stringify(evidence)).not.toContain('secret');
  });

  it('rejects invalid identifiers and unrecognized actions', () => {
    expect(recoveryEvidence({ ...record, id: 'secret' })).toBeNull();
    expect(recoveryEvidence({ ...record, action: 'secret' } as unknown as MaintenanceEntry)).toBeNull();
  });
});
