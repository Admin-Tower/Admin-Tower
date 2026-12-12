import { members, TargetDrift } from '../target-drift';
import { MaintenanceTemplates, Template, TemplateList } from '../maintenance-templates';
import { AutomationTargets } from '../automation.service';
import { MaintenanceOutcome } from '../maintenance-outcome';
import { retrySelection, RolloutSummary } from '../rollout-summary';
import { RunLog } from '../run-log/run-log';
import { HealthOutcomeView } from '../health-outcomes';
import { MaintenanceWindow, MaintenanceWindowReview } from '../maintenance-window';
import { Component, DestroyRef, OnInit, computed, inject, signal } from '@angular/core';
import { DatePipe } from '@angular/common';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatProgressBarModule } from '@angular/material/progress-bar';
import { HostsService } from '../../hosts/hosts.service';
import { InventorySelection } from '../../hosts/inventory-selection.service';
import { AutomationService } from '../automation.service';
import { REBOOT_LABELS, RebootRun, RebootsService } from './reboots.service';

@Component({
  selector: 'tower-reboot',
  imports: [TargetDrift, TemplateList, MaintenanceOutcome, RolloutSummary, RunLog, RouterLink, DatePipe, MatButtonModule, MatProgressBarModule, HealthOutcomeView, MaintenanceWindowReview],
  templateUrl: './reboot.html',
})
export class Reboot implements OnInit {
  recoveryLabel(result: RebootRun['results'][number], kind: 'service' | 'http') {
    if (result.host.settings.maintenanceCheck?.kind !== kind) return 'Not configured';
    switch (result.healthOutcomes?.postflight) {
      case 'passed': return 'Passed';
      case 'failed': return 'Failed';
      case 'timed-out': return 'Timed out';
      case 'access-denied': return 'Access denied';
      default: return 'Unconfirmed';
    }
  }
  private readonly hosts = inject(HostsService);
  private readonly automation = inject(AutomationService);
  private readonly service = inject(RebootsService);
  private readonly destroyRef = inject(DestroyRef);
  readonly desktop = this.hosts.desktop;
  readonly selection = inject(InventorySelection);
  readonly reviewHostId = signal<string | null>(null);
  readonly reviewHosts = computed(() => {
    const id = this.reviewHostId();
    return id === null ? this.selection.selectedHosts() : this.selection.hosts().filter(host => host.id === id);
  });
  readonly missingTargets = computed(() => this.reviewHostId() === null
    ? this.selection.missingCount() > 0 : this.reviewHosts().length !== 1);
  readonly reviewMatchesTarget = computed(() => {
    const id = this.reviewHostId(), results = this.run()?.results;
    return id === null || (results?.length === 1 && results[0].host.id === id);
  });
  readonly run = signal<RebootRun | null>(null);
  readonly reviewHostsSnapshot = computed(() => this.run()?.results.map(result => result.host) ?? []);
  readonly reviewBaseline = computed(() => {
    const run = this.run();
    return run && !run.active ? this.templates.baseline('reboot', run.id) : undefined;
  });
  readonly templates = inject(MaintenanceTemplates);
  private submitted?: { id: string; targets: AutomationTargets };
  readonly canUseTemplate = computed(() => this.loaded() && !this.loading() && !this.pending() && !this.pollError() &&
    !this.targetsError() && !this.run()?.readOnly && !this.run()?.active && !this.unresolved() &&
    !['paused', 'canary-review'].includes(this.run()?.phase ?? ''));
  saveTemplate(name: string) {
    const run = this.run();
    const window = this.maintenanceWindow();
    if (!run || run.phase !== 'review' || run.readOnly || run.active || window === undefined || !name.trim()) return;
    const targets = this.submitted?.id === run.id ? this.submitted.targets :
      { hostIds: run.results.map(r => r.host.id), groupIds: [] };
    this.templates.save({ name: name.trim(), members: members(this.reviewHostsSnapshot()), targets, action: 'reboot',
      policy: { window, minimumHealthy: this.minimumHealthy(), canary: '', size: 1, failureLimit: 1 } });
  }
  async useTemplate(item: Template) {
    if (!this.canUseTemplate() || this.reviewHostId() !== null || item.action !== 'reboot') return;
    this.templates.message.set('');
    await this.perform(async () => {
      const run = await this.service.preview(item.targets);
      this.templates.remember(item.action, run.id, item.members ? { name: item.name, members: item.members } : undefined);
      this.submitted = { id: run.id, targets: item.targets };
      this.maintenanceWindow.set(item.policy.window);
      this.minimumHealthy.set(item.policy.minimumHealthy);
      this.acknowledged.set(false);
      return run;
    });
  }
  readonly loading = signal(true);
  readonly loaded = signal(false);
  readonly pending = signal(false);
  readonly fitBatches = computed(() => this.reviewHostsSnapshot().map(host => [host.settings.name]));
  readonly maintenanceWindow = signal<MaintenanceWindow | null | undefined>(null);
  readonly error = signal('');
  readonly targetsError = signal('');
  readonly pollError = signal('');
  readonly unresolved = computed(() => this.run()?.results.some(r => ['launching', 'running', 'unknown'].includes(r.state)) ?? false);
  readonly acknowledged = signal(false);
  readonly canPreview = computed(() => this.desktop && this.loaded() && !this.loading() && !this.pending() && !this.pollError() && !this.targetsError()
    && !this.run()?.readOnly && !this.run()?.active && !this.unresolved() && this.reviewHosts().length > 0 && !this.missingTargets());
  readonly canApply = computed(() => this.desktop && !this.pending() && !this.pollError() && !this.run()?.readOnly && this.run()?.phase === 'review'
    && !this.run()?.active && this.run()?.results.length && this.run()?.results.every(r => r.state === 'ready') && this.reviewMatchesTarget() && (this.reviewHostId() === null || !this.missingTargets()) && this.acknowledged());
  readonly labels = REBOOT_LABELS;
  readonly status = computed(() => {
    const run = this.run();
    if (!run) return '';
    if (run.active) return run.phase === 'preview' ? 'Inspecting hosts…' : 'Rebooting · waiting for verification';
    if (run.phase === 'review') return 'Review before rebooting';
    const counts = new Map<string, number>();
    for (const result of run.results) {
      const label = this.labels[result.state];
      counts.set(label, (counts.get(label) ?? 0) + 1);
    }
    return [...counts].map(([label, count]) => label + ' · ' + count).join(', ');
  });
  private timer?: ReturnType<typeof setTimeout>;
  private revision = 0;
  constructor() {
    const query = inject(ActivatedRoute, { optional: true })?.queryParamMap.subscribe(params => {
      this.reviewHostId.set(params.get('host'));
      this.acknowledged.set(false);
    });
    this.destroyRef.onDestroy(() => query?.unsubscribe());
    this.destroyRef.onDestroy(() => { ++this.revision; clearTimeout(this.timer); });
  }
  ngOnInit() { if (this.desktop) { void this.refreshTargets(); void this.poll(); } }
  async refreshTargets() {
    this.loading.set(true); this.targetsError.set('');
    try {
      const [hosts, groups] = await Promise.all([this.hosts.list(), this.automation.groups()]);
      if (this.destroyRef.destroyed) return;
      this.selection.hosts.set(hosts); this.selection.groups.set(groups);
    } catch (error) { this.targetsError.set(String(error)); }
    finally { this.loading.set(false); }
  }
  async poll() {
    if (!this.desktop || this.destroyRef.destroyed || this.pending()) return;
    clearTimeout(this.timer);
    const revision = ++this.revision;
    try {
      const run = await this.service.latest();
      if (this.destroyRef.destroyed || revision !== this.revision) return;
      if (run?.id !== this.run()?.id || run?.phase !== 'review') this.acknowledged.set(false);
      this.run.set(run); this.loaded.set(true); this.pollError.set('');
    } catch (error) {
      if (this.destroyRef.destroyed || revision !== this.revision) return;
      this.pollError.set(String(error));
    }
    if (this.run()?.active || this.run()?.readOnly) this.timer = setTimeout(() => void this.poll(), 1500);
  }
  async preview() {
    if (!this.canPreview()) return;
    const id = this.reviewHostId();
    const targets = id === null ? this.selection.snapshot() : { hostIds: [id], groupIds: [] };
    this.acknowledged.set(false);
    const baseline = id === null ? this.selection.baseline() : undefined;
    await this.perform(async () => {
      const run = await this.service.preview(targets);
      this.templates.remember('reboot', run.id, baseline);
      this.submitted = { id: run.id, targets };
      this.maintenanceWindow.set(null);
      this.minimumHealthy.set(1);
      if (id === null) this.selection.consume(targets);
      return run;
    });
  }
  async retryFailed() {
    const previous = this.run();
    if (!previous || !this.canUseTemplate()) return;
    const retry = retrySelection(previous);
    if (!retry.allowed) return;
    const targets = { hostIds: retry.failed.map(host => host.id), groupIds: [] };
    if (!this.reviewMatchesTarget()) return;
    this.acknowledged.set(false);
    await this.perform(async () => {
      const current = await this.service.latest();
      if (!current || current.id !== previous.id || !retrySelection(current).allowed ||
          JSON.stringify(retrySelection(current).failed) !== JSON.stringify(retry.failed)) {
        throw new Error('Results changed. Review the latest run first.');
      }
      const run = await this.service.preview(targets);
      this.submitted = { id: run.id, targets };
      return run;
    });
  }
  async apply(status?: HTMLElement) {
    const run = this.run();
    const window = this.maintenanceWindow();
    if (!run || !this.canApply() || window === undefined) return;
    this.acknowledged.set(false);
    const minimum = this.minimumHealthy();
    if (!this.validMinimum(run.results.length)) return;
    status?.focus();
    if (run.results.length > 1) {
      await this.perform(() => this.service.apply(run.id, window ?? undefined, minimum));
    } else {
      await this.perform(() => window ? this.service.apply(run.id, window) : this.service.apply(run.id));
    }
  }
  readonly minimumHealthy = signal(1);
  validMinimum(count: number) {
    const minimum = this.minimumHealthy();
    return count < 2 || (Number.isInteger(minimum) && minimum >= 1 && minimum < count);
  }
  async refresh() {
    const run = this.run();
    if (!run || run.readOnly || !this.desktop || this.pending() || run.active) return;
    await this.perform(() => this.service.refresh(run.id));
  }
  async stop() {
    const run = this.run();
    if (!run || run.readOnly || !this.desktop || this.pending() || !run.active) return;
    await this.perform(async () => { await this.service.stop(run.id); return { ...run, stopRequested: true }; });
  }
  private async perform(operation: () => Promise<RebootRun>) {
    this.pending.set(true); this.error.set('');
    ++this.revision; clearTimeout(this.timer);
    try {
      const run = await operation();
      if (!this.destroyRef.destroyed) this.run.set(run);
    } catch (error) { if (!this.destroyRef.destroyed) this.error.set(String(error)); }
    finally { this.pending.set(false); }
    if (!this.destroyRef.destroyed) await this.poll();
  }
}
