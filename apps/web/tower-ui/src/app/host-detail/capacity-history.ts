import { HostOverview } from '../hosts/hosts.service';
import { inspectionData } from './inspection-data';

interface Sample { at: number; used: string; total: string; available: string; percent: number }
export interface Trend { device: string; type: string; samples: Sample[]; status: string }
export type Trends = Record<string, Trend>;

export function updateCapacity(trends: Trends, snapshot: HostOverview, selected?: string): Trends {
  const section = snapshot.sections.find(item => item.id === 'storage');
  const next = { ...trends };
  if (selected) {
    if (next[selected]) { delete next[selected]; return next; }
    next[selected] = { device: '', type: '', status: '', samples: [] };
  }
  const data = section && section.status === 'ok' && !section.truncated ? inspectionData(section) : null;
  for (const [mount, trend] of Object.entries(next)) {
    const matches = data?.rows.filter(row => row[6] === mount) ?? [];
    if (!data || data.unparsed.length || matches.length !== 1) {
      next[mount] = { ...trend, status: data && !data.unparsed.length && !matches.length
        ? 'Mount missing. History paused.' : 'Incomplete or ambiguous observation. History paused.' };
      continue;
    }
    const [device, type, total, used, available, usage] = matches[0];
    const changed = !!trend.device && (device !== trend.device || type !== trend.type);
    const at = snapshot.collectedAt;
    if (at < (trend.samples[trend.samples.length - 1]?.at ?? 0)) continue;
    const samples = changed ? [] : trend.samples.filter(item => item.at !== at);
    samples.push({ at, used, total, available, percent: parseInt(usage, 10) });
    next[mount] = { device, type, samples: samples.slice(-48),
      status: changed ? 'Device or filesystem changed. Started a new series.' : '' };
  }
  return next;
}

export function savedCapacity(key: string): Trends {
  try {
    const value: Trends = JSON.parse(localStorage.getItem(key) ?? '{}');
    const entries = Object.entries(value);
    if (entries.length <= 16 && entries.every(([mount, trend]) => mount.startsWith('/') &&
      typeof trend.device === 'string' && typeof trend.type === 'string' && typeof trend.status === 'string' &&
      Array.isArray(trend.samples) && trend.samples.length <= 48 && trend.samples.every(item =>
        Number.isSafeInteger(item.at) && Number.isFinite(item.percent) &&
        [item.used, item.total, item.available].every(field => typeof field === 'string')))) return value;
  } catch { /* Continue without saved data. */ }
  return {};
}
