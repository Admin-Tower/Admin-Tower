import { Component, computed, input, output } from '@angular/core';
import { downloadJson } from '../download-json';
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

export function retrySelection(run: PackageRun | RebootRun) {
  const failed = run.results.filter(result => result.state === 'failed').map(result => result.host);
  const uncertain = run.results.filter(result => ['unknown', 'launching', 'running'].includes(result.state)).map(result => result.host);
  return { failed, uncertain, allowed: !run.active && !run.readOnly && run.phase === 'finished' && !!failed.length && !uncertain.length };
}

@Component({
  selector: 'tower-rollout-summary',
  template: `
    @if (selection().uncertain.length) {
      <p role="status">Refresh remote status before retrying. Unconfirmed hosts
        @for (host of selection().uncertain; track host.id) { {{ host.settings.name }}{{ $last ? '' : ', ' }} }
      </p>
    }
    @if (selection().failed.length) {
      <details class="my-2 text-sm">
        <summary class="cursor-pointer">Review failed hosts ({{ selection().failed.length }})</summary>
        <p>Check for partial changes before requesting a fresh preview. Successful and skipped hosts are omitted.</p>
        <ul>@for (host of selection().failed; track host.id) { <li>{{ host.settings.name }}</li> }</ul>
        <button type="button" class="rounded-md border px-3 py-1" [disabled]="disabled() || !selection().allowed" (click)="retry.emit()">Preview failed hosts</button>
      </details>
    }
    @if (summary().runId) { <button type="button" class="rounded-md border px-3 py-1 text-sm" (click)="download()">Download summary</button> }`,
})
export class RolloutSummary {
  readonly action = input.required<'packages' | 'reboot'>();
  readonly run = input.required<PackageRun | RebootRun>();
  readonly retry = output<void>();
  readonly disabled = input(false);
  readonly selection = computed(() => retrySelection(this.run()));
  readonly summary = computed(() => rolloutSummary(this.action(), this.run()));

  download() {
    const summary = this.summary();
    downloadJson(`admin-tower-${summary.action}-${summary.runId}.json`, summary);
  }
}
