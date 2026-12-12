import { Host, HostOverview, connectionKey } from '../hosts/hosts.service';
import { inspectionData } from './inspection-data';

interface Observation { time: number; units: string[] }

export function failedUnits(snapshot: HostOverview): Observation | null {
  const section = snapshot.sections.find(item => item.id === 'failedServices');
  if (!section || section.status !== 'ok' || section.truncated) return null;
  const { rows, unparsed } = inspectionData(section);
  if (unparsed.length || rows.some(row => row[2] !== 'failed') ||
      rows.length !== section.output.split('\n').filter(line => line.trim()).length) return null;
  return { time: snapshot.collectedAt, units: rows.map(row => row[0]).sort() };
}

export async function observationKey(host: Host) {
  const bytes = new TextEncoder().encode(connectionKey(host));
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return host.id + '.' + Array.from(digest, n => n.toString(16).padStart(2, '0')).join('');
}

function valid(item: Observation) {
  return Number.isSafeInteger(item?.time) && item.time > 0 && Array.isArray(item.units)
    && item.units.every(unit => typeof unit === 'string' && /^\S+\.service$/.test(unit));
}

export function recordFailures(endpoint: string, current: Observation) {
  const key = 'admin-tower.failed-services.v1.' + endpoint;
  let previous: Observation[] = [];
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? '[]');
    if (Array.isArray(saved)) previous = saved.filter(valid).slice(-2);
  } catch { /* Start with a new baseline if the stored sample is unreadable. */ }
  const last = previous[previous.length - 1];
  if (last && last.time > current.time) return null;
  if (last && last.time === current.time) previous.pop();
  const baseline = previous[previous.length - 1];
  const history = [...previous, current].slice(-2);
  try { localStorage.setItem(key, JSON.stringify(history)); }
  catch { return null; }
  if (!baseline) return { time: current.time, since: null, added: [], resolved: [] };
  const old = new Set(baseline.units);
  const now = new Set(current.units);
  return { time: current.time, since: baseline.time, added: current.units.filter(unit => !old.has(unit)),
    resolved: baseline.units.filter(unit => !now.has(unit)) };
}
