import { forecast, ReviewSchedule, validSchedule } from './review-schedule';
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
  tagLimit?: number;
  groupLimit?: number;
  canary: string;
  minimumHealthy: number;
}
export interface Template {
  schedule?: ReviewSchedule;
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
  if (!p || (item.schedule !== undefined && !validSchedule(item.schedule)) || (item.members !== undefined && !validMembers(item.members)) || typeof item.name !== 'string' || !item.name.trim() || item.name.length > 80 ||
      !['packages', 'kernel', 'reboot'].includes(item.action) ||
      !ids(item.targets?.hostIds) || !ids(item.targets?.groupIds) || !item.targets.hostIds.length && !item.targets.groupIds.length ||
      [p.tagLimit, p.groupLimit].some(n => n !== undefined && (!Number.isInteger(n) || n < 1 || n > p.size)) ||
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
  readonly focus = signal<Template | null>(null);
  updateSchedule(item: Template, delivered = false) {
    if (!valid(item)) { this.message.set('Choose a valid reminder time and zone.'); return; }
    const entries = this.entries().map(entry => entry.action === item.action && entry.name === item.name ? item : entry);
    this.write(entries, delivered ? '' : item.schedule ? 'Reminder saved.' : 'Reminder removed.');
    if (delivered) this.entries.set(entries);
  }
  readonly entries = signal(this.load());
  readonly message = signal('');
  save(item: Template) {
    if (!valid(item)) { this.message.set('Check the name, targets and rollout settings.'); return; }
    const others = this.entries().filter(entry => entry.action !== item.action || entry.name !== item.name);
    const previous = this.entries().find(entry => entry.action === item.action && entry.name === item.name);
    this.write([{ ...item, schedule: previous?.schedule }, ...others], 'Saved ' + item.name + ' on this device.');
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
          <div class="flex flex-wrap items-center gap-2" [class.bg-amber-50]="store.focus() === item">
            @if (store.focus() === item) { <strong>Due for review</strong> }
            <button matButton [disabled]="disabled()" (click)="preview.emit(item)">Preview {{ item.name }} · {{ item.action }}</button>
            <span>{{ item.targets.hostIds.length }} hosts · {{ item.targets.groupIds.length }} groups</span>
            <button matButton [disabled]="disabled()" (click)="store.remove(item)" [attr.aria-label]="'Remove ' + item.name">Remove</button>
            <details (input)="previewTimes.set(null)" (change)="previewTimes.set(null)">
              <summary class="cursor-pointer">{{ item.schedule ? 'Reminder · ' + item.schedule.time + ' ' + item.schedule.zone : 'Add reminder' }}</summary>
              <p>Reminders run while Admin-Tower is open. The latest missed review appears on startup.</p>
              <label>Repeat
                <select #weekday>
                  @for (label of days; track label) {
                    <option [value]="$index - 1" [selected]="(item.schedule?.weekday ?? -1) === $index - 1">{{ label }}</option>
                  }
                </select>
              </label>
              <label>Time <input #time type="time" [value]="item.schedule?.time ?? '09:00'"></label>
              <label>Time zone <input #zone maxlength="100" [value]="item.schedule?.zone ?? localZone"></label>
              <button matButton (click)="showTimes(item, +weekday.value, time.value, zone.value)">Preview next three reminders</button>
              @if (previewTimes(); as preview) {
                @if (preview.item === item) {
                  <div role="status">
                    @if (preview.lines.length) {
                      <strong>Local time in {{ preview.zone }} and corresponding UTC time</strong>
                      <ul>@for (line of preview.lines; track line) { <li>{{ line }}</li> }</ul>
                    } @else { Choose a valid reminder time and time zone. }
                  </div>
                }
              }
              <button matButton (click)="schedule(item, +weekday.value, time.value, zone.value)">Save reminder</button>
              @if (item.schedule) {
                <button matButton (click)="removeSchedule(item)">Remove reminder</button>
              }
            </details>
          </div>
        }
      </section>
    }
    @if (store.message()) { <p role="status" class="text-sm">{{ store.message() }}</p> }
  `,
})
export class TemplateList {
  readonly store = inject(MaintenanceTemplates);
  readonly days = ['Daily', 'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
  readonly localZone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  readonly previewTimes = signal<{ item: Template; zone: string; lines: string[] } | null>(null);
  showTimes(item: Template, weekday: number, time: string, zone: string) {
    const now = Date.now();
    const lines = forecast({ weekday, time, zone: zone.trim(), since: now }, now);
    this.previewTimes.set({ item, zone: zone.trim(), lines });
  }
  schedule(item: Template, weekday: number, time: string, zone: string) {
    this.store.updateSchedule({ ...item, schedule: { weekday, time, zone: zone.trim(), since: Date.now() } });
  }
  removeSchedule(item: Template) { this.store.updateSchedule({ ...item, schedule: undefined }); }
  readonly reboot = input(false);
  readonly disabled = input(false);
  readonly preview = output<Template>();
  readonly items = computed(() => this.store.entries().filter(item => (item.action === 'reboot') === this.reboot())
    .sort((a, b) => Number(this.store.focus() === b) - Number(this.store.focus() === a)));
}
