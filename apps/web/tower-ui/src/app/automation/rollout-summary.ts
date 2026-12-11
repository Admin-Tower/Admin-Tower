import { Component, computed, input } from '@angular/core';
import type { PackageRun } from './packages/package-updates.service';
import type { RebootRun } from './reboot/reboots.service';

const states = new Set(['waiting', 'ready', 'launching', 'running', 'unknown', 'successful', 'failed', 'skipped']);
const verification = new Set(['passed', 'failed', 'timed-out', 'access-denied']);
const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

function timestamp(seconds?: number) {
  return typeof seconds === 'number' && Number.isSafeInteger(seconds) && seconds >= 0 && seconds <= 8_640_000_000_000
    ? new Date(seconds * 1000).toISOString() : null;
}

export function rolloutSummary(action: 'packages' | 'reboot', run: PackageRun | RebootRun) {
  return {
    schemaVersion: 1,
    runId: uuid.test(run.id) ? run.id : null,
    action,
    exportedAt: new Date().toISOString(),
    hosts: run.results.map(result => {
      const { baseline, postflight } = result.healthOutcomes ?? {};
      return {
        hostId: uuid.test(result.host.id) ? result.host.id : null,
        state: states.has(result.state) ? result.state : 'unknown',
        reviewedAt: timestamp(result.plan?.createdAt),
        observedAt: timestamp(result.observedAt),
        verification: {
          maintenance: result.state === 'successful' ? 'passed' : null,
          baseline: baseline && verification.has(baseline) ? baseline : null,
          postflight: postflight && verification.has(postflight) ? postflight : null,
        },
        rebootRequired: result.rebootRequired === true,
      };
    }),
  };
}

@Component({
  selector: 'tower-rollout-summary',
  template: '@if (summary().runId) { <button type="button" class="rounded-md border px-3 py-1 text-sm" (click)="download()">Download summary</button> }',
})
export class RolloutSummary {
  readonly action = input.required<'packages' | 'reboot'>();
  readonly run = input.required<PackageRun | RebootRun>();
  readonly summary = computed(() => rolloutSummary(this.action(), this.run()));

  download() {
    const summary = this.summary();
    const url = URL.createObjectURL(new Blob([JSON.stringify(summary, null, 2) + '\n'], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = `admin-tower-${summary.action}-${summary.runId}.json`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
}
