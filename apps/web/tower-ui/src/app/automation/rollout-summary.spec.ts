import { describe, expect, it } from 'vitest';
import type { PackageRun } from './packages/package-updates.service';
import { rolloutSummary } from './rollout-summary';

const runId = 'c0d3a33c-12b9-4c7b-aa7a-610101010101';
const hostId = 'c0d3a33c-12b9-4c7b-aa7a-610101010102';

describe('rollout summary', () => {
  it('exports observed state, timestamps and verification without sensitive fields', () => {
    const run = {
      id: runId,
      targetLabel: 'private.example',
      results: [{
        host: { id: hostId, settings: { address: '192.0.2.17', authentication: { filename: 'private-key' } } },
        plan: { createdAt: 1 }, observedAt: 2, state: 'successful', rebootRequired: true,
        logs: 'Authorization: secret123', message: 'deploy:password@private.example',
        healthOutcomes: { baseline: 'passed', postflight: 'passed' },
      }],
    } as unknown as PackageRun;
    const summary = rolloutSummary('packages', run);
    expect(summary).toMatchObject({ runId, action: 'packages', hosts: [{
      hostId, state: 'successful', reviewedAt: '1970-01-01T00:00:01.000Z',
      observedAt: '1970-01-01T00:00:02.000Z', rebootRequired: true,
      verification: { maintenance: 'passed', baseline: 'passed', postflight: 'passed' },
    }] });
    for (const secret of ['private.example', '192.0.2.17', 'private-key', 'secret123', 'password']) {
      expect(JSON.stringify(summary)).not.toContain(secret);
    }
  });
});
