export interface MaintenanceEntry {
  id: string;
  action: 'packages' | 'reboot' | 'release-upgrade' | 'ping' | 'hostname';
  state: string;
  archived?: boolean;
  snapshot?: {
    name: string;
    address: string;
    port: number;
    approvedAt: number | null;
    kernel: boolean;
    transitions?: { state: string; at: number }[];
    checks?: { baseline?: string | null; postflight?: string | null };
  } | null;
  archivedAt: number | null;
}

export const MAINTENANCE_ACTIONS = {
  packages: 'Package updates',
  reboot: 'Reboot',
  'release-upgrade': 'Release upgrade',
  ping: 'Ping',
  hostname: 'Hostname change',
};

const states = new Set([
  'waiting', 'ready', 'launching', 'running', 'unknown', 'successful', 'failed', 'skipped',
  'upgrading', 'rebooting', 'restored', 'succeeded', 'unreachable', 'timed-out', 'cancelled',
]);
const checks = new Set(['passed', 'failed', 'timed-out', 'access-denied']);
const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

function time(seconds?: number | null) {
  return typeof seconds === 'number' && Number.isSafeInteger(seconds) && seconds > 0 && seconds <= 8640000000000
    ? new Date(seconds * 1000).toISOString() : null;
}

function check(value?: string | null) {
  return typeof value === 'string' && checks.has(value) ? value : null;
}

// Construct a new report from allowlisted fields. Never spread a host or worker response.
export function recoveryEvidence(entry: MaintenanceEntry) {
  if (typeof entry.id !== 'string' || !uuid.test(entry.id) || typeof entry.action !== 'string' || !Object.keys(MAINTENANCE_ACTIONS).includes(entry.action)) return null;
  const snapshot = entry.snapshot;
  return {
    schemaVersion: 1,
    runId: entry.id,
    action: entry.action === 'packages' && snapshot?.kernel ? 'kernel' : entry.action,
    state: states.has(entry.state) ? entry.state : 'unknown',
    approvedAt: time(snapshot?.approvedAt),
    archivedAt: entry.archived ? time(entry.archivedAt) : null,
    transitions: (snapshot?.transitions ?? []).slice(-32).map(event => ({
      state: states.has(event.state) ? event.state : 'unknown',
      at: time(event.at),
    })),
    checks: {
      baseline: check(snapshot?.checks?.baseline),
      postflight: check(snapshot?.checks?.postflight),
    },
  };
}
