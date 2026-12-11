import { DatePipe } from '@angular/common';
import { Component, computed, DestroyRef, inject, OnInit, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { connectionKey, Host, HostsService } from '../hosts/hosts.service';
import { PackageUpdatesService } from './packages/package-updates.service';
import { RebootsService } from './reboot/reboots.service';

interface Finding {
  id: string;
  host: Host;
  label: string;
  timestamp: number | null;
  route: string[];
  params?: Record<string, string>;
}

@Component({
  imports: [DatePipe, RouterLink],
  template: `
    <section class="mx-auto max-w-5xl">
      <a routerLink="/automation">Automation</a>
      <h1>Maintenance inbox</h1>
      <p>Review the latest observations and unresolved maintenance from your saved inventory.</p>
      @if (loading()) { <p role="status">Loading maintenance findings…</p> }
      @if (error()) { <p role="alert">{{ error() }}</p> }
      @if (!loading()) {
        <ul class="grid list-none gap-2 p-0" aria-label="Maintenance findings">
          @for (finding of findings(); track finding.id) {
            <li class="rounded-lg border border-[var(--tower-border)] p-3">
              <a [routerLink]="finding.route" [queryParams]="finding.params">{{ finding.host.settings.name }} · {{ finding.label }}</a>
              <div class="text-sm text-[var(--tower-muted)]">{{ finding.timestamp ? (finding.timestamp | date:'medium') : 'Observation time unavailable' }}</div>
            </li>
          } @empty {
            <li>No maintenance findings from the available observations.</li>
          }
        </ul>
      }
    </section>
  `,
})
export class MaintenanceInbox implements OnInit {
  private readonly inventory = inject(HostsService);
  private readonly packages = inject(PackageUpdatesService);
  private readonly reboots = inject(RebootsService);
  private readonly destroyRef = inject(DestroyRef);
  private readonly hosts = signal<Host[]>([]);
  private readonly jobs = signal<Finding[]>([]);
  readonly loading = signal(true);
  readonly error = signal('');
  readonly findings = computed(() => {
    const observations: Finding[] = [];
    for (const host of this.hosts()) {
      const info = this.inventory.systemInfo()[host.id];
      if (info?.settings !== connectionKey(host)) continue;
      const timestamp = info.updatedAt || null;
      if (info.error || (timestamp && Date.now() - timestamp >= 120_000)) {
        observations.push({ id: host.id + '-stale', host, label: timestamp ? 'Stale host information' : 'Host information unavailable',
          timestamp, route: ['/hosts', host.id] });
      }
      if (info.health?.rebootRequired) {
        observations.push({ id: host.id + '-reboot', host, label: 'Reboot required',
          timestamp: info.health.collectedAt * 1000, route: ['/automation/reboot'], params: { host: host.id } });
      }
      const failed = info.health?.failedServices ?? 0;
      if (failed > 0) {
        observations.push({ id: host.id + '-services', host, label: `${failed} failed ${failed === 1 ? 'service' : 'services'}`,
          timestamp: (info.health?.collectedAt ?? 0) * 1000, route: ['/hosts', host.id], params: { tab: 'services' } });
      }
    }
    return [...this.jobs(), ...observations].sort((a, b) => (b.timestamp ?? 0) - (a.timestamp ?? 0));
  });

  async ngOnInit() {
    if (!this.inventory.desktop) {
      this.error.set('Open Admin-Tower for Linux to review maintenance findings.');
      this.loading.set(false);
      return;
    }
    const loads = await Promise.allSettled([this.inventory.list(), this.packages.latest(), this.reboots.latest(),
      invoke<{ id: string; host: Host; state: string; approvedAt: number; lastResponseAt?: number; recoveryRequired?: boolean } | null>('latest_release_upgrade')]);
    if (this.destroyRef.destroyed) return;
    const [hosts, packages, reboots, upgrade] = loads;
    if (hosts.status === 'fulfilled') this.hosts.set(hosts.value);
    const jobs: Finding[] = [];
    for (const [result, kind, route] of [
      [packages, 'Package update', 'packages'], [reboots, 'Reboot', 'reboot'],
    ] as const) {
      if (result.status !== 'fulfilled' || !result.value) continue;
      for (const item of result.value.results) {
        if (!['launching', 'running', 'unknown'].includes(item.state)) continue;
        jobs.push({ id: `${route}-${result.value.id}-${item.host.id}`, host: item.host, label: `${kind} needs follow-up`,
          timestamp: item.plan?.createdAt ? item.plan.createdAt * 1000 : null, route: ['/automation', route] });
      }
    }
    const release = upgrade.status === 'fulfilled' ? upgrade.value : null;
    if (release && !['successful', 'restored'].includes(release.state) && (release.state !== 'failed' || release.recoveryRequired)) {
      jobs.push({ id: 'release-' + release.id, host: release.host, label: 'Release upgrade needs follow-up',
        timestamp: (release.lastResponseAt ?? release.approvedAt) * 1000, route: ['/automation/upgrade-readiness'], params: { host: release.host.id } });
    }
    this.jobs.set(jobs);
    if (loads.some(result => result.status === 'rejected')) this.error.set('Some maintenance sources are unavailable.');
    this.loading.set(false);
  }
}
