import { downloadBlob, downloadJson } from '../download-json';
import { trends, trendsCsv } from './maintenance-trends';
import { Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { MAINTENANCE_ACTIONS, MaintenanceEntry } from './maintenance-entry';

export function historyRows(history: Record<string, MaintenanceEntry[]>, names: Map<string, string>) {
  return Object.entries(history).flatMap(([host, entries]) => entries.map(entry => {
    const time = entry.snapshot?.approvedAt ?? entry.archivedAt ?? entry.snapshot?.transitions?.slice(-1)[0]?.at;
    const date = time ? new Date(time * 1000) : null;
    return {
      host, name: names.get(host) ?? entry.snapshot?.name ?? host,
      original: entry.snapshot?.name, id: entry.id, outcome: entry.state,
      action: entry.snapshot?.kernel ? 'Kernel update' : MAINTENANCE_ACTIONS[entry.action],
      day: date && Number.isFinite(date.getTime()) ? date.toISOString().slice(0, 10) : '',
      time: time ?? 0,
    };
  })).sort((a, b) => b.time - a.time);
}

export type HistoryRow = ReturnType<typeof historyRows>[number];

export function filterRuns(rows: HistoryRow[], query: string, action: string, outcome: string, day: string) {
  const term = query.trim().toLowerCase();
  return rows.filter(row => (!action || row.action === action) && (!outcome || row.outcome === outcome)
    && (!day || row.day === day)
    && [row.name, row.original, row.host, row.id].some(value => value?.toLowerCase().includes(term)));
}

@Component({
  selector: 'tower-run-history',
  imports: [RouterLink],
  templateUrl: './run-history.html',
})
export class RunHistory {
  private readonly inventory = inject(HostsService);
  readonly observedAt = signal('');
  readonly exportFailed = signal(false);

  exportTrends(format: 'csv' | 'json') {
    const observedAtUtc = this.observedAt();
    if (!observedAtUtc || this.loading() || this.error() || !this.matches().length) return;
    this.exportFailed.set(false);
    try {
      if (format === 'json') {
        downloadJson('maintenance-trends.json', { schemaVersion: 1, observedAtUtc, buckets: trends(this.matches()) });
      } else {
        downloadBlob('maintenance-trends.csv', new Blob([trendsCsv(this.matches(), observedAtUtc)], { type: 'text/csv;charset=utf-8' }));
      }
    } catch { this.exportFailed.set(true); }
  }

  readonly rows = signal<HistoryRow[]>([]);
  readonly loading = signal(false);
  readonly error = signal(false);
  readonly query = signal('');
  readonly day = signal('');
  readonly outcome = signal('');
  readonly action = signal('');
  readonly actions = computed(() => [...new Set(this.rows().map(row => row.action))].sort());
  readonly outcomes = computed(() => [...new Set(this.rows().map(row => row.outcome))].sort());
  readonly matches = computed(() => filterRuns(this.rows(), this.query(), this.action(), this.outcome(), this.day()));
  readonly limit = signal(50);

  clear() {
    this.query.set('');
    this.day.set('');
    this.action.set('');
    this.outcome.set('');
    this.limit.set(50);
  }

  async refresh() {
    if (this.loading()) return;
    this.loading.set(true);
    this.error.set(false);
    try {
      const [history, hosts] = await Promise.all([
        invoke<Record<string, MaintenanceEntry[]>>('search_maintenance_history'),
        this.inventory.list(),
      ]);
      this.observedAt.set(new Date().toISOString());
      this.rows.set(historyRows(history, new Map(hosts.map(host => [host.id, host.settings.name]))));
    } catch { this.error.set(true); }
    finally { this.loading.set(false); }
  }
}
