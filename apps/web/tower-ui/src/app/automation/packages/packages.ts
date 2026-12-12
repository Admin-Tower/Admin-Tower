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
import { Router, RouterLink } from '@angular/router';
import { MatButtonModule } from '@angular/material/button';
import { MatProgressBarModule } from '@angular/material/progress-bar';
import { HostsService } from '../../hosts/hosts.service';
import { InventorySelection } from '../../hosts/inventory-selection.service';
import { AutomationService } from '../automation.service';
import { DeferredReason, PackageRun, PackageUpdatesService } from './package-updates.service';

@Component({
  selector: 'tower-packages',
  imports: [TargetDrift, TemplateList, MaintenanceOutcome, RolloutSummary, RunLog, RouterLink, DatePipe, MatButtonModule, MatProgressBarModule, HealthOutcomeView, MaintenanceWindowReview],
  templateUrl: './packages.html',
})
export class Packages implements OnInit {
  private readonly router = inject(Router);
  private readonly hosts = inject(HostsService);
  private readonly automation = inject(AutomationService);
  private readonly service = inject(PackageUpdatesService);
  private readonly destroyRef = inject(DestroyRef);
  readonly desktop = this.hosts.desktop;
  readonly selection = inject(InventorySelection);
  readonly run = signal<PackageRun | null>(null);
  readonly reviewHostsSnapshot = computed(() => this.run()?.results.map(result => result.host) ?? []);
  readonly reviewBaseline = computed(() => {
    const run = this.run();
    return run && !run.active ? this.templates.baseline(run.kernel ? 'kernel' : 'packages', run.id) : undefined;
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
    this.templates.save({ name: name.trim(), members: members(this.reviewHostsSnapshot()), targets, action: run.kernel ? 'kernel' : 'packages',
      policy: { window, ...this.domainLimits(), minimumHealthy: 1, canary: this.canaryHostId(), size: this.batchSize(), failureLimit: this.failureLimit() } });
  }
  async useTemplate(item: Template) {
    if (!this.canUseTemplate() || item.action === 'reboot') return;
    this.templates.message.set('');
    await this.perform(async () => {
      const run = await this.service.preview(item.targets, item.action === 'kernel');
      this.templates.remember(item.action, run.id, item.members ? { name: item.name, members: item.members } : undefined);
      this.submitted = { id: run.id, targets: item.targets };
      this.maintenanceWindow.set(item.policy.window);
      this.batchSize.set(item.policy.size);
      this.tagLimit.set(item.policy.tagLimit ?? 0);
      this.groupLimit.set(item.policy.groupLimit ?? 0);
      this.failureLimit.set(item.policy.failureLimit);
      this.canaryHostId.set(item.policy.canary);
      return run;
    });
  }
  readonly loading = signal(true);
  readonly loaded = signal(false);
  readonly pending = signal(false);
  readonly fitBatches = computed(() => {
    const canary = this.run()?.phase === 'review' && this.canaryHostId();
    if (canary) {
      const first = this.run()?.results.find(result => result.host.id === canary);
      return first ? [[first.host.settings.name]] : [];
    }
    return this.reviewedBatches().map(batch => batch.map(result => result.host.settings.name));
  });
  readonly maintenanceWindow = signal<MaintenanceWindow | null | undefined>(null);
  readonly canaryHostId = signal('');
  readonly batchSize = signal(1);
  readonly tagLimit = signal(0);
  readonly groupLimit = signal(0);
  readonly domainLimits = computed(() => ({
    ...(this.tagLimit() ? { tagLimit: this.tagLimit() } : {}),
    ...(this.groupLimit() ? { groupLimit: this.groupLimit() } : {}),
  }));
  readonly domainConflict = computed(() => {
    const run = this.run();
    if (!run || run.phase === 'review' && this.canaryHostId()) return '';
    const limits = run.phase === 'paused' ? run.batchPolicy : this.domainLimits();
    if (!limits?.tagLimit && !limits?.groupLimit) return '';
    for (const [index, batch] of this.reviewedBatches().entries()) {
      if (limits.tagLimit) {
        const counts = new Map<string, number>();
        for (const { host } of batch) {
          for (const tag of new Set(host.settings.tags)) {
            const count = (counts.get(tag) ?? 0) + 1;
            if (count > limits.tagLimit) return `Batch ${index + 1} exceeds the limit for tag ${tag}.`;
            counts.set(tag, count);
          }
        }
      }
      if (limits.groupLimit) {
        for (const group of this.selection.groups()) {
          const ids = new Set(group.memberIds);
          if (batch.filter(r => ids.has(r.host.id)).length > limits.groupLimit)
            return `Batch ${index + 1} exceeds the limit for group ${group.name}.`;
        }
      }
    }
    return '';
  });
  readonly failureLimit = signal(1);
  readonly reviewedBatches = computed(() => {
    const remaining = this.run()?.results.filter(result => result.state === 'ready') ?? [];
    const run = this.run();
    const size = run?.phase === 'paused' ? run.batchPolicy?.size ?? 1 : this.batchSize();
    return Array.from({ length: Math.ceil(remaining.length / size) }, (_, index) =>
      remaining.slice(index * size, (index + 1) * size));
  });
  readonly error = signal('');
  readonly targetsError = signal('');
  readonly pollError = signal('');
  readonly unresolved = computed(() => this.run()?.results.some(r => ['launching', 'running', 'unknown'].includes(r.state)) ?? false);
  readonly canPause = computed(() => {
    const run = this.run();
    return !!run?.active && !run.readOnly && run.phase === 'apply' &&
      (!run.canaryHostId || run.results.some(result => result.host.id === run.canaryHostId && result.state === 'successful'));
  });
  readonly packageCount = computed(() => this.run()?.results.reduce((count, r) => count + (r.plan?.packages.length ?? 0), 0) ?? 0);
  readonly deferredCount = computed(() => this.run()?.results.reduce((count, r) => count + (r.plan?.deferred.length ?? 0), 0) ?? 0);
  readonly deferredHelp: Record<DeferredReason, { label: string; action: string }> = {
    held: { label: 'Held', action: 'Review the package hold before lifting it.' },
    protected: { label: 'Protected', action: 'Use a separate kernel, firmware, or boot maintenance window.' },
    phased: { label: 'Phased rollout', action: 'Wait for Ubuntu to offer the update to this host, then preview again.' },
    dependencies: { label: 'Dependency changes', action: 'Review the required dependency changes in a separate maintenance window.' },
  };
  readonly deferredGroups = computed(() => {
    const groups = new Map<string, { label: string; action: string; names: string[] }[]>();
    for (const { host, plan } of this.run()?.results ?? []) {
      if (!plan?.deferred.length) continue;
      const byReason = new Map<string, string[]>();
      for (const name of plan.deferred) {
        const reason = plan.deferredReasons?.[name];
        const key = reason && Object.prototype.hasOwnProperty.call(this.deferredHelp, reason) ? reason : 'unknown';
        const names = byReason.get(key) ?? [];
        names.push(name);
        byReason.set(key, names);
      }
      groups.set(host.id, Array.from(byReason, ([key, names]) => ({
        ...(key === 'unknown' ? { label: 'Reason unavailable', action: 'Preview again to see the reason.' }
          : this.deferredHelp[key as DeferredReason]), names,
      })));
    }
    return groups;
  });
  readonly emptyPreview = computed(() => {
    const run = this.run();
    return run?.phase === 'review' && !run.dependencies && !run.active && run.results.length > 0
      && run.results.every(r => r.state === 'ready' && r.plan?.packages.length === 0);
  });
  resultLabel(result: PackageRun['results'][number]) {
    if (result.state === 'ready' && result.plan?.dependencyReview) return 'Simulation only';
    if (result.state === 'ready' && result.plan?.packages.length === 0) {
      return result.plan.deferred.length ? 'Updates deferred' : 'Up to date';
    }
    return this.labels[result.state];
  }
  needsDatabaseReview(message: string) {
    return ['dpkg --audit reported package database problems.', 'The package database contains an unfinished transaction.',
      'Installed packages have broken dependencies.'].some(prefix => message.startsWith(prefix));
  }
  hasHashicorpSignatureError(message: string) {
    const repositories = message.match(/^APT could not verify a repository signature \(([^)]+)\)\./)?.[1];
    return repositories?.split(', ').includes('apt.releases.hashicorp.com') ?? false;
  }
  readonly canPreview = computed(() => this.desktop && this.loaded() && !this.loading() && !this.pending() && !this.pollError() && !this.targetsError()
    && !this.run()?.readOnly && !this.run()?.active && !this.unresolved() && this.selection.selectedHosts().length > 0 && !this.selection.missingCount());
  readonly canApply = computed(() => {
    const run = this.run();
    return this.desktop && !this.pending() && !this.pollError() && !!run && !this.domainConflict() && !run.dependencies && !run.readOnly && !run.active &&
      (run.phase !== 'review' || !this.canaryHostId() || run.results.some(r => r.host.id === this.canaryHostId() && r.plan?.packages.length)) &&
      (!run.kernel || run.results.every(({ plan }) => plan?.bootRequiredMiB && plan.kernelFlavor && plan.runningKernel && plan.bootTarget)) &&
      ['review', 'canary-review', 'paused'].includes(run.phase)
      && run.results.some(result => result.state === 'ready')
      && run.results.every(result => result.state === 'ready' || (run.phase === 'canary-review' &&
        result.host.id === run.canaryHostId && result.state === 'successful') ||
        (run.phase === 'paused' && ['successful', 'failed'].includes(result.state))) && this.packageCount() > 0;
  });
  readonly labels: Record<PackageRun['results'][number]['state'], string> = {
    waiting: 'Inspecting', ready: 'Ready for review', launching: 'Starting', running: 'Updating',
    unknown: 'Outcome unconfirmed', successful: 'Successful', failed: 'Needs attention', skipped: 'Not started',
  };
  private timer?: ReturnType<typeof setTimeout>;
  private revision = 0;
  constructor() {
    this.destroyRef.onDestroy(() => { ++this.revision; clearTimeout(this.timer); });
  }
  ngOnInit() { if (this.desktop) { void this.refreshTargets(); void this.poll(); } }
  reviewReboot(hostId: string) {
    if (this.run()?.active || this.unresolved() || this.pending()) return;
    this.selection.hostIds.set([hostId]);
    this.selection.groupIds.set([]);
    return this.router.navigateByUrl('/automation/reboot');
  }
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
      this.run.set(run); this.loaded.set(true); this.pollError.set('');
    } catch (error) {
      if (this.destroyRef.destroyed || revision !== this.revision) return;
      this.pollError.set(String(error));
    }
    if (this.run()?.active || this.run()?.readOnly) this.timer = setTimeout(() => void this.poll(), 1500);
  }
  async preview(kernel: boolean | 'dependencies' = false) {
    if (!this.canPreview()) return;
    const targets = this.selection.snapshot();
    const baseline = this.selection.baseline();
    await this.perform(async () => {
      const run = await (kernel === 'dependencies' ? this.service.simulate(targets)
        : kernel ? this.service.preview(targets, true) : this.service.preview(targets));
      this.templates.remember(run.kernel ? 'kernel' : 'packages', run.id, baseline);
      this.submitted = { id: run.id, targets };
      this.maintenanceWindow.set(null);
      this.canaryHostId.set('');
      this.batchSize.set(1);
      this.tagLimit.set(0);
      this.groupLimit.set(0);
      this.failureLimit.set(1);
      this.selection.consume(targets);
      return run;
    });
  }
  async retryFailed() {
    const previous = this.run();
    if (!previous || !this.canUseTemplate()) return;
    const retry = retrySelection(previous);
    if (!retry.allowed) return;
    const targets = { hostIds: retry.failed.map(host => host.id), groupIds: [] };

    await this.perform(async () => {
      const current = await this.service.latest();
      if (!current || current.id !== previous.id || !retrySelection(current).allowed ||
          JSON.stringify(retrySelection(current).failed) !== JSON.stringify(retry.failed)) {
        throw new Error('Results changed. Review the latest run first.');
      }
      const run = await (previous.dependencies ? this.service.simulate(targets) : this.service.preview(targets, !!previous.kernel));
      this.canaryHostId.set('');
      this.changeBatchSize(1);
      this.tagLimit.set(0);
      this.groupLimit.set(0);
      this.submitted = { id: run.id, targets };
      return run;
    });
  }
  async apply() {
    const run = this.run();
    const window = this.maintenanceWindow();
    if (!run || !this.canApply() || window === undefined) return;
    const canary = run.phase === 'review' ? this.canaryHostId() || undefined : undefined;
    const size = this.batchSize();
    const batch = run.phase !== 'paused' && !canary && size > 1 ? { size, failureLimit: this.failureLimit(), ...this.domainLimits() } : undefined;
    await this.perform(() => batch ? this.service.apply(run.id, window ?? undefined, canary, batch)
      : window || canary ? this.service.apply(run.id, window ?? undefined, canary)
      : this.service.apply(run.id));
  }
  changeBatchSize(size: number) {
    this.batchSize.set(size);
    this.tagLimit.update(n => Math.min(n, size));
    this.groupLimit.update(n => Math.min(n, size));
    this.failureLimit.update(limit => Math.min(size, limit));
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
  async pause() {
    const run = this.run();
    if (!run || !this.canPause() || this.pending()) return;
    await this.perform(async () => { await this.service.pause(run.id); return { ...run, pauseRequested: true }; });
  }
  private async perform(operation: () => Promise<PackageRun>) {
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
