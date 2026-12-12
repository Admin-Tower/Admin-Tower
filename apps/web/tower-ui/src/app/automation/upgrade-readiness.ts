import { MaintenanceOutcome } from './maintenance-outcome';
import { DatePipe } from '@angular/common';
import { afterNextRender, Component, DestroyRef, ElementRef, Injectable, Injector, OnInit, computed, inject, signal } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { InventorySelection } from '../hosts/inventory-selection.service';
import { AutomationService, AutomationTargets } from './automation.service';
import { HealthOutcomeView, HealthOutcomes } from './health-outcomes';

interface Assessment {
  checks?: Record<string, string>;
  hostId: string;
  hostName: string;
  hostRevision: string;
  current: string | null;
  target: string | null;
  state: 'ready' | 'blocked' | 'unknown';
  issues: { message: string; nextStep: string }[];
  sshStartup?: string;
  applicationBaseline?: 'passed';
}

interface ReleaseUpgrade {
  id: string;
  host: { settings: { name: string; maintenanceCheck?: { target: string } } };
  current: string;
  target: string;
  state: 'upgrading' | 'rebooting' | 'successful' | 'failed' | 'unknown' | 'restored';
  message: string;
  logs: string;
  logSummary?: string;
  lastConfirmedStep: string | null;
  lastResponseAt: number | null;
  connectionLost: boolean;
  recoveryRequired: boolean;
  healthOutcomes?: HealthOutcomes;
}

@Injectable({ providedIn: 'root' })
class ReadinessRun {
  readonly pending = signal(false);
  readonly error = signal('');
  readonly completed = signal<number | null>(null);
  readonly results = signal<Assessment[]>([]);

  async check(targets: AutomationTargets) {
    if (this.pending()) return;
    this.pending.set(true);
    this.error.set('');
    this.completed.set(null);
    try {
      this.results.set(await invoke<Assessment[]>('check_upgrade_readiness', { targets }));
      this.completed.set(Date.now());
    } catch (error) {
      this.error.set(String(error));
    } finally {
      this.pending.set(false);
    }
  }
}

@Component({
  selector: 'tower-upgrade-readiness',
  imports: [MaintenanceOutcome, DatePipe, MatButtonModule, RouterLink, HealthOutcomeView],
  templateUrl: './upgrade-readiness.html',
})
export class UpgradeReadiness implements OnInit {
  private readonly element = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private reviewOpener?: HTMLElement;
  private recoveryOpener?: HTMLElement;
  private focusAfterRender(selector: string, previous?: HTMLElement) {
    afterNextRender(() => {
      if (previous?.isConnected) previous.focus();
      else this.element.nativeElement.querySelector<HTMLElement>(selector)?.focus();
    }, { injector: this.injector });
  }
  private readonly inventory = inject(HostsService);
  private readonly automation = inject(AutomationService);
  readonly run = inject(ReadinessRun);
  readonly selection = inject(InventorySelection);
  private readonly destroy = inject(DestroyRef);
  readonly desktop = this.inventory.desktop;
  readonly loading = signal(true);
  readonly error = signal('');
  readonly upgrade = signal<ReleaseUpgrade | null>(null);
  readonly upgradeError = signal('');
  readonly reviewingRecovery = signal(false);
  readonly upgradeBusy = signal(false);
  readonly submitting = signal(false);
  readonly upgradeLoaded = signal(false);
  readonly approval = signal<Assessment | null>(null);
  readonly approvalHost = computed(() => {
    const approval = this.approval();
    return this.hosts().find(host => host.id === approval?.hostId);
  });
  readonly upgradeAnnouncement = computed(() => {
    const job = this.upgrade();
    if (!job) return '';
    const state = job.connectionLost ? 'Host response unavailable' : this.upgradeLabels[job.state];
    const step = !job.connectionLost && job.lastConfirmedStep ? this.upgradeSteps[job.lastConfirmedStep] : '';
    return [job.host.settings.name, state, step, job.recoveryRequired ? 'Recovery required' : ''].filter(Boolean).join('. ');
  });
  readonly recoveryConfirmed = signal(false);
  readonly upgradeLabels = {
    upgrading: 'Upgrading', rebooting: 'Rebooting', successful: 'Verified',
    failed: 'Needs attention', unknown: 'Outcome unconfirmed', restored: 'Recovery verified',
  };
  readonly upgradeSteps: Record<string, string> = {
    submitted: 'Upgrade submitted', installer: 'Installer started', reboot: 'Reboot requested',
    booted: 'Host responded after reboot', verified: 'Target release verified',
    restored: 'Original release verified',
  };
  readonly unresolved = computed(() => {
    const upgrade = this.upgrade();
    return !!upgrade && upgrade.state !== 'successful' && upgrade.state !== 'restored'
      && (upgrade.state !== 'failed' || upgrade.recoveryRequired);
  });
  private timer?: ReturnType<typeof setTimeout>;
  readonly hostId = inject(ActivatedRoute).snapshot.queryParamMap.get('host');
  readonly hosts = computed(() => this.hostId === null
    ? this.selection.selectedHosts()
    : this.selection.hosts().filter(host => host.id === this.hostId));
  readonly canCheck = computed(() => this.desktop && !this.loading() && !this.error() && !this.run.pending()
    && this.hosts().length > 0 && this.hosts().length <= 32 && (this.hostId !== null || !this.selection.missingCount()));
  readonly columns = [
    { key: 'SSH startup', label: 'SSH startup' }, { key: 'privilege', label: 'Privilege' },
    { key: 'free space', label: 'Disk' }, { key: 'package state', label: 'Packages' }, { key: 'workload', label: 'Workload' },
  ];
  readonly labels = { ready: 'Ready for pilot review', blocked: 'Blocked', unknown: 'Unknown' };

  constructor() {
    this.destroy.onDestroy(() => clearTimeout(this.timer));
  }

  async ngOnInit() {
    if (!this.desktop) return;
    void this.loadUpgrade();
    try {
      const [hosts, groups] = await Promise.all([this.inventory.list(), this.automation.groups()]);
      this.selection.hosts.set(hosts);
      this.selection.groups.set(groups);
    } catch (error) {
      this.error.set(String(error));
    } finally {
      this.loading.set(false);
    }
  }

  check() {
    if (!this.canCheck()) return;
    this.cancelApproval();
    return this.run.check(this.hostId === null
      ? this.selection.snapshot() : { hostIds: [this.hostId], groupIds: [] });
  }

  canReview(result: Assessment) {
    const completed = this.run.completed();
    const [host] = this.hosts();
    return this.upgradeLoaded() && !this.upgradeBusy() && !this.unresolved() && !this.run.pending()
      && this.hosts().length === 1 && host?.id === result.hostId && result.state === 'ready'
      && completed !== null && Date.now() - completed < 15 * 60 * 1000;
  }

  review(result: Assessment, opener?: EventTarget | null) {
    if (!this.canReview(result)) return;
    this.reviewOpener = opener instanceof HTMLElement ? opener : undefined;
    this.approval.set(result);
    this.focusAfterRender('#release-approval-title');
  }

  cancelApproval(restoreFocus = false) {
    this.approval.set(null);
    this.recoveryConfirmed.set(false);
    if (restoreFocus) this.focusAfterRender('#readiness-title', this.reviewOpener);
  }

  reviewRecovery(opener: EventTarget | null) {
    this.recoveryOpener = opener instanceof HTMLElement ? opener : undefined;
    this.reviewingRecovery.set(true);
    this.focusAfterRender('#release-recovery-prompt');
  }

  cancelRecovery() {
    this.reviewingRecovery.set(false);
    this.focusAfterRender('#verify-restored-host', this.recoveryOpener);
  }

  async startUpgrade() {
    const result = this.approval();
    if (!result || !this.canReview(result) || !this.recoveryConfirmed()) return;
    this.cancelApproval();
    this.upgradeBusy.set(true);
    this.submitting.set(true);
    this.upgradeError.set('');
    try {
      this.upgrade.set(await invoke<ReleaseUpgrade>('start_release_upgrade', {
        hostId: result.hostId, hostRevision: result.hostRevision, current: result.current,
        target: result.target, recoveryConfirmed: true,
      }));
      this.focusAfterRender('#release-job-title');
    } catch (error) {
      this.upgradeError.set(String(error));
      await this.loadUpgrade();
    } finally {
      this.submitting.set(false);
      this.upgradeBusy.set(false);
      this.schedule();
    }
  }

  async refreshUpgrade() {
    if (this.upgradeBusy()) return;
    clearTimeout(this.timer);
    this.upgradeBusy.set(true);
    this.upgradeError.set('');
    try {
      const next = await invoke<ReleaseUpgrade | null>('refresh_release_upgrade');
      if (next && !next.logs && this.upgrade()?.id === next.id) next.logs = this.upgrade()?.logs ?? '';
      this.upgrade.set(next);
      this.upgradeLoaded.set(true);
    } catch (error) {
      this.upgradeError.set(String(error));
    } finally {
      this.upgradeBusy.set(false);
      this.schedule();
    }
  }

  async verifyRecovery() {
    const job = this.upgrade();
    if (!job || !this.reviewingRecovery() || this.upgradeBusy()) return;
    clearTimeout(this.timer);
    this.upgradeBusy.set(true);
    this.upgradeError.set('');
    try {
      this.upgrade.set(await invoke<ReleaseUpgrade>('recover_release_upgrade', { runId: job.id }));
      this.reviewingRecovery.set(false);
      this.focusAfterRender('#release-job-title');
    } catch (error) {
      this.upgradeError.set(String(error));
    } finally {
      this.upgradeBusy.set(false);
      this.schedule();
    }
  }

  private async loadUpgrade() {
    try {
      this.upgrade.set(await invoke<ReleaseUpgrade | null>('latest_release_upgrade'));
      this.upgradeLoaded.set(true);
      this.schedule();
    } catch (error) {
      this.upgradeError.set(String(error));
    }
  }

  private schedule() {
    clearTimeout(this.timer);
    const job = this.upgrade();
    if (!this.destroy.destroyed && this.unresolved() && job?.state !== 'failed') {
      this.timer = setTimeout(() => void this.refreshUpgrade(), job?.connectionLost ? 15000 : 4000);
    }
  }
}
