import { TargetBaseline, validMembers } from './target-drift';
import { Component, computed, inject, Injectable, input, output, signal } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { AutomationTargets } from './automation.service';
import { MaintenanceWindow } from './maintenance-window';

export type MaintenanceAction = 'packages' | 'kernel' | 'reboot';
export interface Policy {
  window: MaintenanceWindow | null;
  size: number;
  failureLimit: number;
  canary: string;
  minimumHealthy: number;
}
export interface Template {
  members?: TargetBaseline['members'];
  name: string;
  action: MaintenanceAction;
  targets: AutomationTargets;
  policy: Policy;
}
const key = 'admin-tower.maintenance-templates.v1';
function valid(item: Template): boolean {
  const p = item?.policy;
  const ids = (values: string[]) => Array.isArray(values) && values.every(id => typeof id === 'string' && id.length > 0);
  if (!p || (item.members !== undefined && !validMembers(item.members)) || typeof item.name !== 'string' || !item.name.trim() || item.name.length > 80 ||
      !['packages', 'kernel', 'reboot'].includes(item.action) ||
      !ids(item.targets?.hostIds) || !ids(item.targets?.groupIds) || !item.targets.hostIds.length && !item.targets.groupIds.length ||
      !Number.isInteger(p.size) || p.size < 1 || p.size > 4 || !Number.isInteger(p.failureLimit) ||
      p.failureLimit < 1 || p.failureLimit > p.size || typeof p.canary !== 'string' ||
      !Number.isInteger(p.minimumHealthy) || p.minimumHealthy < 1) return false;
  const w = p.window;
  if (w === null) return true;
  if (!w || typeof w.zone !== 'string' || !w.zone || w.startMinute === w.endMinute ||
      ![w.startMinute, w.endMinute].every(m => Number.isInteger(m) && m >= 0 && m < 1440)) return false;
  try { Intl.DateTimeFormat(undefined, { timeZone: w.zone }); return true; } catch { return false; }
}

@Injectable({ providedIn: 'root' })
export class MaintenanceTemplates {
  private load(): Template[] {
    try {
      const entries = JSON.parse(localStorage.getItem(key) ?? '[]');
      return Array.isArray(entries) ? entries.filter(valid) : [];
    } catch { return []; }
  }
  private readonly references = signal(new Map<string, TargetBaseline>());
  remember(action: MaintenanceAction, id: string, baseline?: TargetBaseline) {
    const key = 'admin-tower.review-baseline.' + action;
    if (!baseline) return;
    this.references.update(map => new Map(map).set(id, baseline));
    try { localStorage.setItem(key, JSON.stringify({ id, baseline })); }
    catch { this.message.set('Target comparison is available only in this session.'); }
  }
  baseline(action: MaintenanceAction, id: string): TargetBaseline | undefined {
    const cached = this.references().get(id);
    if (cached) return cached;
    try {
      const record = JSON.parse(localStorage.getItem('admin-tower.review-baseline.' + action) ?? 'null');
      if (record?.id === id && typeof record.baseline?.name === 'string' && validMembers(record.baseline.members)) return record.baseline;
    } catch { return undefined; }
    return undefined;
  }
  readonly entries = signal(this.load());
  readonly message = signal('');
  save(item: Template) {
    if (!valid(item)) { this.message.set('Check the name, targets and rollout settings.'); return; }
    const others = this.entries().filter(entry => entry.action !== item.action || entry.name !== item.name);
    this.write([item, ...others], 'Saved ' + item.name + ' on this device.');
  }
  remove(item: Template) {
    this.write(this.entries().filter(entry => entry !== item), 'Removed ' + item.name + '.');
  }
  private write(entries: Template[], message: string) {
    try {
      localStorage.setItem(key, JSON.stringify(entries));
      this.entries.set(entries);
      this.message.set(message);
    } catch { this.message.set('Could not update templates on this device.'); }
  }
}

@Component({
  selector: 'tower-maintenance-templates',
  imports: [MatButtonModule],
  template: `
    @if (items().length) {
      <section class="mt-4 border-t border-[var(--tower-border)] pt-3 text-sm">
        <strong>Saved templates</strong>
        <p>Preview the saved targets and settings. Each run needs fresh approval.</p>
        @for (item of items(); track item.action + item.name) {
          <div class="flex flex-wrap items-center gap-2">
            <button matButton [disabled]="disabled()" (click)="preview.emit(item)">Preview {{ item.name }} · {{ item.action }}</button>
            <span>{{ item.targets.hostIds.length }} hosts · {{ item.targets.groupIds.length }} groups</span>
            <button matButton [disabled]="disabled()" (click)="store.remove(item)" [attr.aria-label]="'Remove ' + item.name">Remove</button>
          </div>
        }
      </section>
    }
    @if (store.message()) { <p role="status" class="text-sm">{{ store.message() }}</p> }
  `,
})
export class TemplateList {
  readonly store = inject(MaintenanceTemplates);
  readonly reboot = input(false);
  readonly disabled = input(false);
  readonly preview = output<Template>();
  readonly items = computed(() => this.store.entries().filter(item => (item.action === 'reboot') === this.reboot()));
}
