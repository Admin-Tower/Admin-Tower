import { DatePipe } from '@angular/common';
import { Component, computed, input } from '@angular/core';
import type { PackageRun } from './packages/package-updates.service';
import type { RebootRun } from './reboot/reboots.service';

type Result = PackageRun['results'][number] | RebootRun['results'][number];

@Component({
  selector: 'tower-maintenance-outcome',
  imports: [DatePipe],
  template: `
    <dl class="grid gap-2 text-sm sm:grid-cols-2" aria-label="Maintenance outcome">
      <div><dt class="font-medium">Last confirmed step</dt><dd>{{ step() }}</dd></div>
      <div><dt class="font-medium">{{ action() === 'release' ? 'Last host response' : 'Last check' }}</dt>
        <dd>{{ time() ? (time() * 1000 | date:'medium') : 'Unavailable' }}</dd></div>
      <div class="sm:col-span-2"><dt class="font-medium">Next action</dt><dd>{{ next() }}</dd></div>
    </dl>
  `,
})
export class MaintenanceOutcome {
  readonly action = input.required<'packages' | 'kernel' | 'reboot' | 'release'>();
  readonly result = input<Result>();
  readonly releaseStep = input<string>();
  readonly releaseState = input<string>();
  readonly responseAt = input<number | null>();
  readonly recovery = input(false);
  readonly time = computed(() => this.result()?.observedAt ?? this.responseAt() ?? 0);

  readonly step = computed(() => {
    const result = this.result();
    if (!result) return this.releaseStep() ?? 'Awaiting confirmation';
    if (result.state === 'successful' || result.healthOutcomes?.postflight) {
      switch (this.action()) {
        case 'reboot': return 'New boot verified';
        case 'kernel': return 'Kernel packages verified';
        default: return 'Package versions verified';
      }
    }
    if ('observedBoot' in result && result.observedBoot) return 'Host responded after reboot';
    if (result.healthOutcomes?.baseline === 'passed') return 'Application baseline verified';
    if (result.plan) return this.action() === 'reboot' ? 'Reboot reviewed' : 'Package plan reviewed';
    return 'Awaiting confirmation';
  });

  readonly next = computed(() => {
    const result = this.result();
    const state = result?.state ?? this.releaseState();
    if (this.recovery() || state === 'unknown') {
      return 'Verify the original host and its maintenance records, then refresh status before retrying.';
    }
    if (state === 'skipped') return 'Review the rollout stop reason before scheduling this host again.';
    if (state === 'failed') {
      if (result?.healthOutcomes?.postflight) return 'Restore application health and verify service before continuing.';
      return 'Inspect the failure and current host state before starting another review.';
    }
    if (state === 'restored') return 'Confirm application health on the restored release.';
    if (state !== 'successful') return 'Wait for verification before starting another operation.';
    if (this.action() === 'kernel') return 'Review a reboot and verify the running kernel afterward.';
    if (result?.rebootRequired) return this.action() === 'reboot'
      ? 'Inspect the remaining reboot request before restarting again.'
      : 'Review a reboot during the next maintenance window.';
    return 'No further maintenance required for this run.';
  });
}
