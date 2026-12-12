import { trends, trendsCsv } from './maintenance-trends';
import { filterRuns, historyRows } from './run-history';

describe('run history', () => {
  const rows = historyRows({
    a: [{ id: 'shared', action: 'packages', state: 'successful', archivedAt: 172800,
      snapshot: { name: 'Previous', address: 'localhost', port: 22, kernel: true, approvedAt: 86399 } }],
    b: [{ id: 'shared', action: 'packages', state: 'failed', archivedAt: 86400 },
      { id: 'other', action: 'ping', state: 'successful', archivedAt: null }],
  }, new Map([['a', 'Current'], ['b', 'Backup']]));

  it('groups host records by UTC day and outcome without exporting identities or arbitrary states', () => {
    const sample = [...rows, rows[0], { ...rows[2], outcome: '=formula' }];
    expect(trends(sample)).toEqual([
      { day: '1970-01-01', outcome: 'successful', count: 1 },
      { day: '1970-01-02', outcome: 'failed', count: 2 },
      { day: 'undated', outcome: 'successful', count: 1 },
      { day: 'undated', outcome: 'unknown', count: 1 },
    ]);
    const csv = trendsCsv(sample, '2026-01-01T00:00:00Z');
    expect(csv).toContain('2026-01-01T00:00:00Z,1970-01-02,failed,2');
    expect(csv).not.toMatch(/formula|Current|shared|Previous/);
  });

  it('combines filters and retains the original host and run identity across renames', () => {
    for (const query of ['prev', 'CURRENT', 'shared']) {
      expect(filterRuns(rows, query, 'Kernel update', 'successful', '1970-01-01'))
        .toEqual([expect.objectContaining({ host: 'a', id: 'shared' })]);
    }
    expect(filterRuns(rows, '', 'Package updates', 'successful', '')).toEqual([]);
    expect(filterRuns(rows, '', '', '', '1970-01-02')).toEqual([rows[0]]);
    expect(filterRuns(rows, '', '', '', '')).toHaveLength(3);
  });
});
