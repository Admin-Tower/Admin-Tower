import { DestroyRef, Injectable, effect, inject, signal, untracked } from '@angular/core';
import { InventorySelection } from './inventory-selection.service';
import { Host, HostsService, PortScanRun } from './hosts.service';

/** Observe native automatic scans; navigation never dispatches another scan. */
@Injectable({ providedIn: 'root' })
export class PortScans {
  private readonly hosts = inject(HostsService);
  private readonly selection = inject(InventorySelection);
  private automaticTimer?: ReturnType<typeof setTimeout>;
  private automatic = false;
  private syncing = false;
  private readonly starting = new Set<string>();
  private readonly destroyRef = inject(DestroyRef);
  readonly runs = signal<Record<string, PortScanRun>>({});
  readonly pending = signal<ReadonlySet<string>>(new Set());
  readonly errors = signal<Record<string, string>>({});
  private readonly timers = new Map<string, ReturnType<typeof setTimeout>>();
  constructor() {
    effect(() => {
      const hosts = this.selection.hosts();
      untracked(() => {
        this.automatic = this.hosts.desktop && hosts.length > 0;
        clearTimeout(this.automaticTimer);
        if (this.automatic) void this.sync();
      });
    });
    this.destroyRef.onDestroy(() => { clearTimeout(this.automaticTimer); for (const timer of this.timers.values()) clearTimeout(timer); });
  }
  private async sync() {
    if (this.syncing || this.destroyRef.destroyed) return;
    this.syncing = true;
    try {
      const runs = await this.hosts.portScans();
      if (this.destroyRef.destroyed) return;
      const ids = new Set(this.selection.hosts().map(host => host.id));
      for (const run of runs) {
        if (ids.has(run.hostId) && !this.starting.has(run.hostId)) this.accept(run);
      }
    } catch {
      // Retain cached observations during a temporary IPC failure.
    } finally {
      this.syncing = false;
      if (this.automatic && !this.destroyRef.destroyed) {
        clearTimeout(this.automaticTimer);
        this.automaticTimer = setTimeout(() => void this.sync(), 1000);
      }
    }
  }
  current(host: Host) {
    const run = this.runs()[host.id];
    return run?.address === host.settings.address && run.sshPort === host.settings.port ? run : undefined;
  }
  summary(host: Host) {
    const run = this.current(host);
    const snapshot = run?.snapshot;
    if (!snapshot) return this.pending().has(host.id) ? 'Scanning…' : run?.error || this.errors()[host.id] ? 'Scan failed' : 'Waiting to scan…';
    return `${snapshot.counts['open'] ?? 0} open · ${snapshot.counts['filtered'] ?? 0} filtered`;
  }
  errorMessage(host: Host) {
    const error = this.errors()[host.id] || this.current(host)?.error || '';
    if (!error) return '';
    if (/install.*nmap/i.test(error)) return 'Install Nmap on this computer to scan ports.';
    if (/ansible.*install|install.*ansible/i.test(error)) return 'Install Ansible on this computer to scan ports.';
    if (/capacity reached/i.test(error)) return 'Other hosts are being scanned. Please try again shortly.';
    if (/already running/i.test(error)) return 'This host is already being scanned.';
    if (/timed out|timeout/i.test(error)) return 'The scan took too long. Please try again.';
    if (/resolve|name or service/i.test(error)) return 'The host address could not be found. Check its address and try again.';
    return 'Could not complete the scan. Check your connection and try again.';
  }

  async start(host: Host, scope: 'common' | 'full' = 'common') {
    if (!this.hosts.desktop || this.pending().has(host.id)) return;
    this.starting.add(host.id);
    this.pending.update(ids => new Set([...ids, host.id]));
    this.errors.update(errors => ({ ...errors, [host.id]: '' }));
    try {
      const run = await this.hosts.startPortScan(host.id, scope);
      if (run.hostId !== host.id) throw new Error('Scan returned a different host.');
      this.accept(run);
    } catch (error) { this.fail(host.id, error); }
    finally { this.starting.delete(host.id); }
  }
  async refresh(id: string) {
    if (this.destroyRef.destroyed) return;
    clearTimeout(this.timers.get(id));
    try {
      const run = await this.hosts.latestPortScan(id);
      if (!run || run.hostId !== id) throw new Error('Port scan status is unavailable.');
      this.errors.update(errors => ({ ...errors, [id]: '' }));
      this.accept(run);
    } catch (error) { this.fail(id, error); }
  }
  private accept(run: PortScanRun) {
    if (this.destroyRef.destroyed) return;
    const previous = this.runs()[run.hostId];
    if (previous && ((previous.startedAt ?? 0) > (run.startedAt ?? 0)
        || (previous.id === run.id && !previous.active && run.active))) return;
    if (previous?.id !== run.id || (previous.active && !run.active)) {
      this.errors.update(errors => ({ ...errors, [run.hostId]: '' }));
    }
    this.runs.update(runs => ({ ...runs, [run.hostId]: run }));
    if (run.active) {
      this.pending.update(ids => new Set([...ids, run.hostId]));
      if (!this.automatic) this.timers.set(run.hostId, setTimeout(() => void this.refresh(run.hostId), 1000));
    } else this.finish(run.hostId);
  }
  private finish(id: string) {
    this.pending.update(ids => { const next = new Set(ids); next.delete(id); return next; });
    clearTimeout(this.timers.get(id)); this.timers.delete(id);
  }
  private fail(id: string, error: unknown) {
    if (this.destroyRef.destroyed) return;
    this.errors.update(errors => ({ ...errors, [id]: String(error) }));
    this.finish(id);
  }
}
