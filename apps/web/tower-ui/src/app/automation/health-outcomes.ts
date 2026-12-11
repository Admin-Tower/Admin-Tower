import { Component, input } from '@angular/core';

export interface HealthOutcomes {
  baseline?: string | null;
  postflight?: string | null;
}

@Component({
  selector: 'tower-health-outcomes',
  template: `
    <dl class="grid gap-1 text-xs text-[var(--tower-muted)] sm:grid-cols-2" aria-label="Application health outcomes">
      <div><dt class="font-medium">Baseline</dt><dd>{{ label(outcomes()?.baseline) }}</dd></div>
      <div><dt class="font-medium">Postflight</dt><dd>{{ label(outcomes()?.postflight) }}</dd></div>
    </dl>
  `,
})
export class HealthOutcomeView {
  readonly outcomes = input<HealthOutcomes>();
  label(status?: string | null) {
    switch (status) {
      case 'passed': return 'Passed';
      case 'failed': return 'Failed';
      case 'timed-out': return 'Timed out';
      case 'access-denied': return 'Access denied';
      default: return 'Awaiting a result';
    }
  }
}
