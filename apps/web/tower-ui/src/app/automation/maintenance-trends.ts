import type { HistoryRow } from './run-history';

const outcomes = new Set(['successful', 'succeeded', 'restored', 'failed', 'skipped', 'unknown',
  'waiting', 'ready', 'launching', 'running', 'upgrading', 'rebooting', 'unreachable', 'timed-out', 'cancelled']);

export function trends(rows: HistoryRow[]) {
  const groups = new Map<string, { day: string; outcome: string; count: number }>();
  for (const row of rows) {
    const day = /^\d{4}-\d{2}-\d{2}$/.test(row.day) ? row.day : 'undated';
    const outcome = outcomes.has(row.outcome) ? row.outcome : 'unknown';
    const key = day + '/' + outcome;
    const bucket = groups.get(key) ?? { day, outcome, count: 0 };
    bucket.count++;
    groups.set(key, bucket);
  }
  return [...groups.values()].sort((a, b) => a.day.localeCompare(b.day) || a.outcome.localeCompare(b.outcome));
}

export function trendsCsv(rows: HistoryRow[], observedAt: string) {
  return ['observedAtUtc,dayUtc,outcome,count', ...trends(rows).map(row =>
    [observedAt, row.day, row.outcome, row.count].join(','))].join('\r\n') + '\r\n';
}
