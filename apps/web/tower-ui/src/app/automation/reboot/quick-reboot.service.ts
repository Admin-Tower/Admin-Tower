import { computed, inject, Injectable, signal } from '@angular/core';
import { Host, HostsService } from '../../hosts/hosts.service';
import { REBOOT_LABELS, RebootRun, RebootsService } from './reboots.service';

@Injectable({ providedIn: 'root' })
export class QuickReboot {
  private readonly desktop = inject(HostsService).desktop;
  private readonly reboots = inject(RebootsService);
  readonly rowReboot = signal<RebootRun | null>(null);
  readonly rebootHost = signal<Host | null>(null);
  readonly rebootPending = signal(false);
  readonly rebootError = signal('');
  readonly rebootFeedback = computed(() => {
    const run = this.rowReboot();
    const result = run?.results.find(result => result.host.id === this.rebootHost()?.id);
    if (this.rebootError()) return { label: 'Status unavailable', busy: false, attention: true, detail: this.rebootError() };
    const state = result?.state;
    if (state === 'successful') return { label: result?.rebootRequired ? 'Reboot verified · reboot still required' : 'Reboot verified', busy: false, attention: !!result?.rebootRequired, detail: '' };
    if (state === 'failed' || state === 'unknown' || state === 'skipped') return {
      label: REBOOT_LABELS[state],
      busy: false, attention: true, detail: result?.message ?? '',
    };
    if (run && !run.active && !this.rebootPending()) {
      return { label: REBOOT_LABELS.skipped, busy: false, attention: true, detail: 'The review did not confirm this host.' };
    }
    return { label: REBOOT_LABELS.running,
      busy: this.rebootPending() || !!run?.active, attention: false, detail: '' };
  });
  private rebootTimer?: ReturnType<typeof setTimeout>;
  async quickReboot(host: Host, status?: HTMLElement) {
    if (!this.desktop || host.settings.maintenanceExclusion || this.rebootPending() || this.rowReboot()?.active) return;
    clearTimeout(this.rebootTimer);
    this.rebootHost.set(host); this.rowReboot.set(null);
    status?.focus({ preventScroll: true });
    await this.rebootOperation(async () => {
      let run = await this.reboots.preview({ hostIds: [host.id], groupIds: [] });
      const reviewId = run.id;
      while (run.active && run.phase === 'preview') {
        this.rowReboot.set(run);
        await new Promise(resolve => setTimeout(resolve, 1500));
        const latest = await this.reboots.latest();
        if (!latest || latest.id !== reviewId) throw new Error('Reboot review changed. No reboot submitted.');
        run = latest;
      }
      this.rowReboot.set(run);
      if (run.phase !== 'review' || run.active || run.results.length !== 1
          || run.results[0].host.id !== host.id || run.results[0].state !== 'ready') return run;
      // The row click authorizes this one fresh review only. Polling never retries apply.
      return this.reboots.apply(reviewId);
    });
  }
  async refreshReboot() {
    const run = this.rowReboot();
    if (!run || this.rebootPending()) return;
    await this.rebootOperation(() => this.reboots.refresh(run.id));
  }
  async pollReboot() {
    const expected = this.rowReboot()?.id;
    if (!expected) return;
    await this.rebootOperation(async () => {
      const run = await this.reboots.latest();
      if (!run || run.id !== expected) throw new Error('Reboot review changed. Review this host again.');
      return run;
    });
  }
  private async rebootOperation(operation: () => Promise<RebootRun>) {
    clearTimeout(this.rebootTimer);
    this.rebootPending.set(true); this.rebootError.set('');
    try {
      const run = await operation();
      this.rowReboot.set(run);
    } catch (error) { this.rebootError.set(String(error)); }
    finally { this.rebootPending.set(false); }
    if (this.rowReboot()?.active && !this.rebootError()) {
      this.rebootTimer = setTimeout(() => void this.pollReboot(), 1500);
    }
  }
}
