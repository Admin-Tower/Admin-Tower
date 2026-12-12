import { members, TargetBaseline, validMembers } from '../automation/target-drift';
import { computed, Injectable, signal } from '@angular/core';
import { Host } from './hosts.service';
import { AutomationTargets, HostGroup, PingRun } from '../automation/automation.service';

/** Explicit host and group choices survive navigation until successfully submitted. */
@Injectable({ providedIn: 'root' })
export class InventorySelection {
  private readonly restored = signal<string | null>(null);
  readonly baseline = computed<TargetBaseline | undefined>(() => {
    const saved = this.savedSelections().find(entry => entry.name === this.restored());
    if (!saved?.members || JSON.stringify(saved.targets) !== JSON.stringify(this.snapshot())) return undefined;
    return { name: saved.name, members: saved.members };
  });
  readonly savedSelections = signal(this.loadSavedSelections());
  private loadSavedSelections(): { name: string; targets: AutomationTargets; members?: TargetBaseline['members'] }[] {
    try {
      const saved = JSON.parse(localStorage.getItem('admin-tower.saved-targets.v1') ?? '[]');
      return Array.isArray(saved) ? saved.filter(item => typeof item?.name === 'string' &&
        (item.members === undefined || validMembers(item.members)) &&
        Array.isArray(item?.targets?.hostIds) && Array.isArray(item?.targets?.groupIds) &&
        [...item.targets.hostIds, ...item.targets.groupIds].every(id => typeof id === 'string')).slice(0, 20) : [];
    } catch { return []; }
  }
  saveSelection(name: string) {
    const label = name.trim().slice(0, 80);
    if (!label || !this.hasSelection()) return;
    const entries = [{ name: label, targets: this.snapshot(), members: members(this.selectedHosts()) }, ...this.savedSelections().filter(entry => entry.name !== label)].slice(0, 20);
    localStorage.setItem('admin-tower.saved-targets.v1', JSON.stringify(entries));
    this.savedSelections.set(entries);
    this.restored.set(label);
  }
  restoreSelection(name: string) {
    const saved = this.savedSelections().find(entry => entry.name === name);
    if (!saved) return;
    this.restored.set(name);
    this.hostIds.set([...saved.targets.hostIds]);
    this.groupIds.set([...saved.targets.groupIds]);
  }
  readonly pingResults = signal<Map<string, PingRun['results'][number]>>(new Map());
  readonly quickOverrides = new Set<string>();
  rememberPing(run: PingRun | null, quick = false) {
    if (!run) return;
    this.pingResults.update(current => {
      const next = new Map(current);
      for (const result of run.results) {
        if (quick) this.quickOverrides.add(result.host.id);
        if (quick || !this.quickOverrides.has(result.host.id)) next.set(result.host.id, result);
      }
      return next;
    });
  }
  readonly hostIds = signal<string[]>([]);
  readonly groupIds = signal<string[]>([]);
  readonly hosts = signal<Host[]>([]);
  readonly groups = signal<HostGroup[]>([]);
  readonly groupColors = computed(() => {
    const palette = ['#1d4ed8', '#7e22ce', '#0f766e', '#b45309', '#be185d', '#0369a1'];
    const colors = new Map<string, string>();
    for (const group of [...this.groups()].sort((a, b) => a.id.localeCompare(b.id))) {
      let hash = 0;
      for (const char of group.id) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
      let index = hash % palette.length;
      if (colors.size < palette.length) {
        while ([...colors.values()].includes(palette[index])) index = (index + 1) % palette.length;
      }
      colors.set(group.id, palette[index]);
    }
    return colors;
  });
  readonly selectedGroups = computed(() => this.groups().filter(group => this.groupIds().includes(group.id)));
  readonly groupHostIds = computed(() => new Set(this.selectedGroups().flatMap(group => group.memberIds)));
  readonly targetIds = computed(() => new Set([...this.hostIds(), ...this.groupHostIds()]));
  readonly selectedHosts = computed(() => this.hosts().filter(host => this.targetIds().has(host.id)));
  readonly hasSelection = computed(() => this.hostIds().length + this.groupIds().length > 0);
  readonly summary = computed(() => [
    this.hostIds().length ? `${this.hostIds().length} host${this.hostIds().length === 1 ? '' : 's'}` : '',
    this.groupIds().length ? `${this.groupIds().length} group${this.groupIds().length === 1 ? '' : 's'}` : '',
  ].filter(Boolean).join(' + '));
  readonly missingCount = computed(() => this.hostIds().filter(id => !this.hosts().some(host => host.id === id)).length
    + this.groupIds().filter(id => !this.groups().some(group => group.id === id)).length);
  select(ids: string[], checked: boolean) {
    const members = new Set(ids);
    this.hostIds.update(current => checked ? [...new Set([...current, ...ids])] : current.filter(id => !members.has(id)));
  }
  selectGroup(id: string, checked: boolean) {
    this.groupIds.update(ids => checked ? [...new Set([...ids, id])] : ids.filter(value => value !== id));
  }
  snapshot(): AutomationTargets { return { hostIds: [...this.hostIds()], groupIds: [...this.groupIds()] }; }
  consume(targets: AutomationTargets) {
    this.restored.set(null);
    this.hostIds.update(ids => ids.filter(id => !targets.hostIds.includes(id)));
    this.groupIds.update(ids => ids.filter(id => !targets.groupIds.includes(id)));
  }
  clear() { this.restored.set(null); this.hostIds.set([]); this.groupIds.set([]); }
}
