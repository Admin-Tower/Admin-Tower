import { Component, computed, input } from '@angular/core';
import { Host } from '../hosts/hosts.service';

export interface TargetBaseline {
  name: string;
  members: { id: string; name: string }[];
}
export function members(hosts: Host[]) {
  return hosts.map(({ id, settings }) => ({ id, name: settings.name }));
}
export function validMembers(value: TargetBaseline['members']) {
  return Array.isArray(value) && value.every(member => typeof member?.id === 'string' && typeof member.name === 'string');
}

export function targetDrift(before: TargetBaseline['members'], hosts: Host[]) {
  const prior = new Set(before.map(member => member.id));
  const current = new Set(hosts.map(host => host.id));
  return {
    added: members(hosts.filter(host => !prior.has(host.id))),
    missing: before.filter(member => !current.has(member.id)),
  };
}

@Component({
  selector: 'tower-target-drift',
  template: `
    @if (baseline(); as saved) {
      @if (drift(); as diff) {
        <section class="my-3 rounded border border-[var(--tower-border)] p-3 text-sm" aria-label="Target changes">
          <strong>{{ saved.name }} · Changes since saved</strong>
          @if (!diff.added.length && !diff.missing.length) { <p>Host membership unchanged.</p> }
          @if (diff.added.length) {
            <p class="font-medium">Added ({{ diff.added.length }})</p>
            <ul>@for (host of diff.added; track host.id) { <li>{{ host.name }}</li> }</ul>
          }
          @if (diff.missing.length) {
            <p class="font-medium">Missing ({{ diff.missing.length }})</p>
            <ul>@for (host of diff.missing; track host.id) { <li>{{ host.name }}</li> }</ul>
          }
        </section>
      }
    }
  `,
})
export class TargetDrift {
  readonly baseline = input<TargetBaseline | undefined>();
  readonly hosts = input.required<Host[]>();
  readonly drift = computed(() => {
    const saved = this.baseline();
    return saved && targetDrift(saved.members, this.hosts());
  });
}
