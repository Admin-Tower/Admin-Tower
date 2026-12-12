import { DestroyRef, Injectable, InjectionToken, inject, signal } from '@angular/core';
import { Router } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { Host, HostsService } from '../hosts/hosts.service';
import { PackageUpdatesService } from './packages/package-updates.service';
import { RebootsService } from './reboot/reboots.service';

export const NOTIFICATION_IPC = new InjectionToken<typeof invoke>("notification IPC", { providedIn: "root", factory: () => invoke });

type Action = 'packages' | 'reboot' | 'release-upgrade';
type Outcome = 'completed' | 'blocked' | 'unresolved';
interface RunState { id: string; state: string; host: Host; waiting?: boolean }

const preference = 'admin-tower.maintenance-notifications.v1';

const historyKey = preference + '.history';
interface Notice { action: Action; outcome: Outcome; host: string; run: string; at: number }

export function readNotices(): Notice[] {
  try {
    const saved = JSON.parse(localStorage.getItem(historyKey) ?? '[]');
    if (!Array.isArray(saved)) return [];
    return saved.filter(item => item && ['packages', 'reboot', 'release-upgrade'].includes(item.action)
      && outcomes.includes(item.outcome) && Number.isSafeInteger(item.at) && item.at > 0 && item.at < 8640000000000000
      && [item.host, item.run].every(value => typeof value === 'string' && /^[a-z0-9_-]{1,128}$/i.test(value)))
      .slice(0, 100).map(({ action, outcome, host, run, at }) => ({ action, outcome, host, run, at }));
  } catch { return []; }
}

const severityKey = preference + '.outcomes';
const outcomes: Outcome[] = ['completed', 'blocked', 'unresolved'];

function savedOutcomes() {
  try {
    const saved = JSON.parse(localStorage.getItem(severityKey) ?? 'null');
    if (Array.isArray(saved)) return outcomes.filter(item => saved.includes(item));
  } catch { /* Retain the original opt-in defaults. */ }
  return outcomes;
}

function initialPreference() {
  try { return localStorage.getItem(preference) === 'on'; }
  catch { return false; }
}

@Injectable({ providedIn: 'root' })
export class MaintenanceNotifications {
  private readonly invoke = inject(NOTIFICATION_IPC);
  private readonly inventory = inject(HostsService);
  private readonly packages = inject(PackageUpdatesService);
  private readonly reboots = inject(RebootsService);
  private readonly router = inject(Router);
  private readonly destroy = inject(DestroyRef);
  private timer?: ReturnType<typeof setTimeout>;
  private revision = 0;
  private baseline = new Map<string, string>();
  readonly outcomes = outcomes;
  readonly selected = signal(savedOutcomes());

  toggleOutcome(outcome: Outcome) {
    const selected = this.selected();
    const next = selected.includes(outcome) ? selected.filter(item => item !== outcome) : [...selected, outcome];
    this.selected.set(next);
    try { localStorage.setItem(severityKey, JSON.stringify(next)); this.warning.set(''); }
    catch { this.warning.set('Notification types changed for this session only.'); }
  }

  readonly history = signal(readNotices());

  saveHistory(items: Notice[]) {
    this.history.set(items);
    try { localStorage.setItem(historyKey, JSON.stringify(items)); }
    catch { this.warning.set('Could not save notification history.'); }
  }

  readonly enabled = signal(initialPreference());
  readonly warning = signal('');

  constructor() {
    this.destroy.onDestroy(() => {
      ++this.revision;
      clearTimeout(this.timer);
    });
    if (this.inventory.desktop && this.enabled()) this.begin();
  }

  toggle() {
    if (!this.inventory.desktop) return;
    this.warning.set('');
    const enabled = !this.enabled();
    try { localStorage.setItem(preference, enabled ? 'on' : 'off'); }
    catch { this.warning.set('Could not save your notification preference.'); return; }
    this.enabled.set(enabled);
    ++this.revision;
    clearTimeout(this.timer);
    this.baseline.clear();
    if (enabled) this.begin();
  }

  private begin() {
    const revision = ++this.revision;
    void this.poll(revision, true);
  }

  private async poll(revision: number, initialize: boolean) {
    const [packages, reboots, release] = await Promise.allSettled([
      this.packages.latest(), this.reboots.latest(), this.observeRelease(),
    ]);
    if (this.revision !== revision) return;
    for (const [action, result] of [['packages', packages], ['reboot', reboots]] as const) {
      if (result.status !== 'fulfilled') continue;
      const run = result.value;
      const entries = run?.results.map(item => ({
        id: run.id, host: item.host, state: item.state, waiting: run.active,
      })) ?? [];
      this.observe(action, entries, revision, initialize);
    }
    if (release.status === 'fulfilled') {
      const job = release.value;
      this.observe('release-upgrade', job ? [job] : [], revision, initialize);
    }
    this.timer = setTimeout(() => void this.poll(revision, false), 6000);
  }

  private async observeRelease() {
    const job = await this.invoke<RunState | null>('latest_release_upgrade');
    if (!job || ['successful', 'restored', 'failed'].includes(job.state)) return job;
    if (this.router.url.startsWith('/automation/upgrade-readiness')) return job;
    return this.invoke<RunState | null>('observe_release_upgrade');
  }

  private observe(action: Action, entries: RunState[], revision: number, initialize: boolean) {
    const notices: Notice[] = [];
    const next = new Map<string, string>();
    const outcomes = new Map<Outcome, RunState>();
    for (const entry of entries) {
      const key = [action, entry.id, entry.host.id].join('/');
      const state = entry.waiting && entry.state !== 'unknown' ? 'working' : entry.state;
      next.set(key, state);
      const outcome: Outcome | undefined = ['successful', 'restored'].includes(state) ? 'completed'
        : state === 'unknown' ? 'unresolved' : state === 'failed' ? 'blocked' : undefined;
      if (!initialize && outcome && this.baseline.get(key) !== state) {
        outcomes.set(outcome, entry);
        notices.push({ action, outcome, host: entry.host.id, run: entry.id, at: Date.now() });
      }
    }
    if (notices.length) this.saveHistory([...notices, ...this.history()].slice(0, 100));
    for (const key of this.baseline.keys()) if (key.startsWith(action + '/')) this.baseline.delete(key);
    for (const [key, state] of next) this.baseline.set(key, state);
    for (const [outcome, entry] of outcomes) {
      if (this.selected().includes(outcome)) void this.notify(action, outcome, entry, revision);
    }
  }

  private async notify(action: Action, outcome: Outcome, entry: RunState, revision: number) {
    try {
      const selected = await this.invoke<boolean>('notify_maintenance', { action, outcome });
      if (selected && revision === this.revision) {
        const route = action === 'release-upgrade' ? 'upgrade-readiness' : action;
        const host = entry.host.id;
        // The timeline keeps the exact reference available when a newer run replaces the current one.
        const current = action === 'packages' ? await this.packages.latest() : action === 'reboot' ? await this.reboots.latest()
          : await this.invoke<RunState | null>('latest_release_upgrade');
        if (revision !== this.revision) return;
        if (current?.id === entry.id) await this.router.navigate(['/automation', route], { queryParams: { host } });
        else await this.router.navigate(['/hosts', host], { queryParams: { run: entry.id } });
      }
    } catch {
      if (revision === this.revision) this.warning.set('Desktop notifications are unavailable. Check your notification service and notify-send.');
    }
  }
}
