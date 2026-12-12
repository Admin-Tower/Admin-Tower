import { reportMetadata, reportText } from '../report-fields';
import { HostTrust } from './host-trust';
import { TargetDrift } from '../automation/target-drift';
import { QuickReboot } from '../automation/reboot/quick-reboot.service';
import { AutomationRunner } from '../automation/automation-runner.service';
import { InventorySelection } from './inventory-selection.service';
import { AutomationService, HostGroup, PingRun } from '../automation/automation.service';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { PortScans } from './port-scans.service';
import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { Clipboard } from '@angular/cdk/clipboard';
import { afterNextRender, Component, DestroyRef, ElementRef, Injector, computed, effect, inject, OnInit, signal, untracked } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormBuilder, ReactiveFormsModule, Validators } from '@angular/forms';
import { MatButtonModule } from '@angular/material/button';
import { MatFormFieldModule } from '@angular/material/form-field';
import { MatInputModule } from '@angular/material/input';
import { MatSelectModule } from '@angular/material/select';
import { MAT_TOOLTIP_DEFAULT_OPTIONS, MatTooltipModule } from '@angular/material/tooltip';
import { MatSnackBar } from '@angular/material/snack-bar';
import { connectionKey, Host, HostsService, HostSystemInfo, IdentityOptions, InventoryImportRow, InventoryRestorePreview, Terminal } from './hosts.service';
import { TriageViews } from './triage-views';
import { downloadBlob, downloadJson } from '../download-json';

const SYSTEM_INSPECTION_LIMIT = 4;
const INVENTORY_WINDOW = 40;
const refreshSeconds = { quiet: 300, balanced: 60, active: 30 };
type RefreshProfile = keyof typeof refreshSeconds;

const INVENTORY_PREFERENCES = 'admin-tower.inventory-view.v1';

const defaultColumns = ['Groups', 'OS', 'Hostname', 'Health'];
const availableColumns = [...defaultColumns, 'Kernel', 'Uptime', 'Tags'];

function inventoryColumns(saved: unknown) {
  return Array.isArray(saved) && saved.every(column => availableColumns.includes(column))
    ? availableColumns.filter(column => saved.includes(column)) : defaultColumns;
}

function inventoryPreferences() {
  try {
    const saved = JSON.parse(localStorage.getItem(INVENTORY_PREFERENCES) ?? '{}');
    return {
      columns: inventoryColumns(saved?.columns),
      profile: (saved?.profile === 'quiet' || saved?.profile === 'active' ? saved.profile : 'balanced') as RefreshProfile,
      layout: saved?.layout === 'cards' ? 'cards' as const : 'list' as const,
      sort: saved?.sort === 'address' || saved?.sort === 'username' ? saved.sort as string : 'name',
      search: typeof saved?.search === 'string' ? saved.search.slice(0, 256) : '',
      attentionOnly: saved?.attentionOnly === true,
    };
  } catch {
    return { columns: defaultColumns, profile: 'balanced' as const, layout: 'list' as const, sort: 'name', search: '', attentionOnly: false };
  }
}

@Component({
  selector: 'tower-hosts',
  providers: [{ provide: MAT_TOOLTIP_DEFAULT_OPTIONS, useFactory: () => ({ ...inject(MAT_TOOLTIP_DEFAULT_OPTIONS, { skipSelf: true }), disableTooltipInteractivity: true }) }],
  imports: [HostTrust, TargetDrift, RouterLink, DatePipe, NgTemplateOutlet, ReactiveFormsModule, MatButtonModule, MatFormFieldModule, MatInputModule, MatSelectModule, MatTooltipModule],
  templateUrl: './hosts.html',
  styleUrl: './hosts.scss'
})
export class Hosts implements OnInit {
  readonly importInput = signal('');
  readonly importRows = signal<InventoryImportRow[] | null>(null);
  readonly acceptedImportRows = computed(() => this.importRows()?.filter(row => row.status === 'accepted').map(row => row.row) ?? []);
  readonly importBusy = signal(false);
  readonly importError = signal('');
  readonly restoreSource = signal('');
  readonly restorePreview = signal<InventoryRestorePreview | null>(null);
  readonly restoreBusy = signal(false);
  readonly restoreError = signal('');
  async saveInventoryBackup() {
    try { downloadBlob('admin-tower-inventory-backup.json', new Blob(
      [JSON.stringify(await this.service.backupInventory())], { type: 'application/json' },
    )); }
    catch (error) { if (!this.destroyRef.destroyed) this.restoreError.set(String(error)); }
  }
  async loadInventoryBackup(file?: File) {
    this.restorePreview.set(null);
    this.restoreSource.set('');
    this.restoreError.set('');
    if (!file || this.restoreBusy()) return;
    if (file.size > 2 * 1024 * 1024 + 1024) { this.restoreError.set('Backup exceeds the inventory size limit.'); return; }
    this.restoreBusy.set(true);
    try { this.restoreSource.set(await file.text()); }
    catch (error) { this.restoreError.set(String(error)); }
    finally { this.restoreBusy.set(false); }
  }
  async restoreInventory(approve: boolean) {
    const revision = this.restorePreview()?.revision;
    if (!this.restoreSource() || this.restoreBusy() || (approve && !revision)) return;
    this.restoreBusy.set(true);
    this.restoreError.set('');
    try {
      const result = await this.service.restoreInventory(this.restoreSource(), approve ? revision : undefined);
      if (this.destroyRef.destroyed) return;
      this.restorePreview.set(result);
      if (approve) {
        this.restoreSource.set('');
        await this.refresh();
        this.status.set(`Restored ${result.addedHosts.length} hosts and ${result.addedGroups.length} groups.`);
      }
    } catch (error) {
      if (!this.destroyRef.destroyed) { this.restorePreview.set(null); this.restoreError.set(String(error)); }
    } finally { this.restoreBusy.set(false); }
  }
  async exportInventory() {
    try { downloadJson('admin-tower-inventory.json', reportMetadata(await this.service.exportMetadata())); }
    catch (error) { if (!this.destroyRef.destroyed) this.error.set(String(error)); }
  }
  updateImportInput(source: string) {
    this.importInput.set(source);
    this.importRows.set(null);
    this.importError.set('');
  }
  async importHosts(approve: boolean) {
    if (this.importBusy() || !this.importInput().trim() ||
      (approve && !this.acceptedImportRows().length)) return;
    this.importBusy.set(true);
    this.importError.set('');
    try {
      const results = await this.service.importHosts(this.importInput(), approve ? this.acceptedImportRows() : undefined);
      if (this.destroyRef.destroyed) return;
      this.importRows.set(results);
      if (approve) {
        this.importInput.set('');
        await this.refresh();
        this.status.set(`Imported ${results.filter(row => row.status === 'accepted').length} hosts.`);
      }
    } catch (error) {
      if (!this.destroyRef.destroyed) this.importError.set(String(error));
    } finally { this.importBusy.set(false); }
  }
  private readonly clipboard = inject(Clipboard);
  private readonly snackBar = inject(MatSnackBar);
  private readonly element = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);
  private readonly preferences = inventoryPreferences();
  readonly controllerOffline = signal(navigator.onLine === false);
  private systemQueue: Host[] = [];
  private networkRevision = 0;
  private networkChanged(online: boolean) {
    if (this.controllerOffline() === !online) return;
    this.controllerOffline.set(!online);
    if (!online) {
      ++this.networkRevision;
      this.systemQueue = [];
      this.systemInfo.update(info => Object.fromEntries(Object.entries(info).map(([id, entry]) =>
        [id, entry.pending ? { ...entry, pending: false } : entry])));
    } else {
      this.retries.clear();
      this.queueSystemInfo(this.hosts());
    }
  }
  private readonly retries = new Map<string, { settings: string; failures: number; next: number }>();
  private activeInspections = 0;
  private readonly activeSystemRequests = new Set<string>();
  readonly automation = inject(AutomationService);
  readonly pingRun = signal<PingRun | null>(null);
  readonly pingError = signal('');
  readonly pingLoaded = signal(false);
  readonly expandedPing = signal<string | null>(null);
  private pingTimer?: ReturnType<typeof setTimeout>;
  private pingRevision = 0;
  readonly pingStatuses = computed(() => {
    const results = this.selection.pingResults();
    return new Map(this.hosts().map(host => {
      const result = results.get(host.id);
      // A rename does not invalidate an SSH/Python reachability result.
      const changed = result && connectionKey(result.host) !== connectionKey(host);
      const error = this.pingError() && (!this.pingRun() || this.pingRun()?.results.some(r => r.host.id === host.id)) ? this.pingError() : '';
      const outcome = error ? 'unavailable' : changed ? 'changed' : result?.outcome ?? (this.pingLoaded() ? 'unchecked' : 'loading');
      const labels: Record<string, string> = {
        waiting: 'Waiting', successful: 'Passed', unreachable: 'Unreachable', failed: 'Failed',
        cancelled: 'Cancelled', 'timed-out': 'Timed out', changed: 'Connection changed',
        unchecked: 'Not checked', loading: 'Loading', unavailable: 'Status unavailable',
      };
      const tooltips: Record<string, string> = {
        successful: 'Up & Running',
        waiting: 'Checking…',
        unreachable: 'Unreachable',
        failed: 'Check failed',
        'timed-out': 'Timed out',
        cancelled: 'Cancelled',
        changed: 'Needs recheck',
        unchecked: 'Not checked',
        loading: 'Loading…',
        unavailable: 'Status unavailable',
      };
      const color = outcome === 'successful' ? 'bg-emerald-500 ring-emerald-500/10' :
        ['unreachable', 'failed', 'timed-out'].includes(outcome) ? 'bg-red-500 ring-red-500/10' :
        outcome === 'waiting' ? 'bg-blue-500 ring-blue-500/10' : 'bg-slate-400 ring-slate-400/10';
      const detail = error || (changed ? 'SSH connection settings changed since this result. Run Ping again.' :
        result ? result.diagnostics || (result.outcome === 'waiting' ? 'Waiting for Ansible to report a result.' : 'No additional diagnostics reported.') : 'No Ping result for this host in the latest run.');
      return [host.id, { outcome, label: labels[outcome], tooltip: tooltips[outcome], color, detail }];
    }));
  });

  async refreshPing() {
    if (!this.service.desktop || this.destroyRef.destroyed) return;
    clearTimeout(this.pingTimer);
    const revision = ++this.pingRevision;
    try {
      const run = await this.automation.latest();
      if (this.destroyRef.destroyed || revision !== this.pingRevision) return;
      this.pingRun.set(run);
      this.selection.rememberPing(run);
      this.pingLoaded.set(true);
      this.pingError.set('');
    } catch (error) {
      if (this.destroyRef.destroyed || revision !== this.pingRevision) return;
      this.pingError.set(error instanceof Error ? error.message : String(error));
    }
    if (this.pingRun()?.active) this.pingTimer = setTimeout(() => void this.refreshPing(), 1000);
  }
  readonly setupAnsible = signal('');
  readonly setupBusy = signal(false);
  async checkSetupAnsible() {
    this.setupBusy.set(true);
    try {
      this.setupAnsible.set(await this.automation.availability());
    } catch (error) {
      this.setupAnsible.set(error instanceof Error ? error.message : String(error));
    } finally { this.setupBusy.set(false); }
  }
  readonly selection = inject(InventorySelection);
  readonly runner = inject(AutomationRunner);
  async quickPing(host: Host) {
    if (this.busy() || this.controllerOffline()) return;
    await this.runner.runPing(host.id);
  }
  readonly quickReboots = inject(QuickReboot);
  readonly rowReboot = this.quickReboots.rowReboot;
  readonly rebootHost = this.quickReboots.rebootHost;
  readonly rebootPending = this.quickReboots.rebootPending;
  readonly rebootError = this.quickReboots.rebootError;
  readonly rebootFeedback = this.quickReboots.rebootFeedback;
  async quickReboot(host: Host, status?: HTMLElement) {
    if (!this.busy()) await this.quickReboots.quickReboot(host, status);
  }
  refreshReboot() { return this.quickReboots.refreshReboot(); }
  pollReboot() { return this.quickReboots.pollReboot(); }
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  readonly groups = this.selection.groups;
  readonly groupId = signal('');
  readonly group = computed(() => this.groups().find(g => g.id === this.groupId()));
  readonly overlapId = signal('');
  readonly memberships = computed(() => {
    const memberships = new Map<string, HostGroup[]>();
    for (const group of this.groups()) {
      for (const id of group.memberIds) memberships.set(id, [...(memberships.get(id) ?? []), group]);
    }
    return memberships;
  });
  readonly overlaps = computed(() => {
    const members = new Set(this.group()?.memberIds ?? []);
    return this.groups().filter(group => group.id !== this.groupId()).map(group => ({
      ...group, count: group.memberIds.filter(id => members.has(id)).length,
    })).filter(group => group.count > 0);
  });
  readonly overlap = computed(() => this.overlaps().find(group => group.id === this.overlapId()));
  chooseGroup(id: string) { this.groupId.set(id); this.overlapId.set(''); }
  groupColor(id: string) { return this.selection.groupColors().get(id); }
  readonly groupEditing = signal(false);
  readonly groupEditId = signal<string | null>(null);
  readonly groupName = signal('');
  readonly selectionName = signal('');
  saveTargetSelection() {
    try { this.selection.saveSelection(this.selectionName()); this.selectionName.set(''); }
    catch { this.error.set('Could not save this selection locally.'); }
  }
  readonly groupTag = signal('');
  readonly selectedHostIds = this.selection.hostIds;
  readonly groupMembers = signal<string[]>([]);
  readonly rowIds = computed(() => this.groupEditing() ? (this.groupTag().trim()
    ? this.hosts().filter(host => host.settings.tags?.includes(this.groupTag().trim())).map(host => host.id)
    : this.groupMembers()) : this.selectedHostIds());
  readonly selectedIds = computed(() => new Set(this.rowIds()));
  readonly allVisibleSelected = computed(() => this.filtered().length > 0 && this.filtered().every(host => this.selectedIds().has(host.id)));
  readonly someVisibleSelected = computed(() => this.filtered().some(host => this.selectedIds().has(host.id)));
  readonly hiddenSelectionCount = computed(() => {
    const visible = new Set(this.filtered().map(host => host.id));
    return this.rowIds().filter(id => !visible.has(id)).length;
  });
  private rangeAnchor = '';
  selectRange(event: Event, id: string) {
    event.preventDefault();
    if ((event instanceof KeyboardEvent && event.repeat) || this.busy() || (this.groupEditing() && this.groupTag().trim())) return;
    const visible = this.filtered().map(host => host.id);
    const end = visible.indexOf(id);
    if (end < 0) return;
    const start = visible.indexOf(this.rangeAnchor);
    if (start < 0) return this.toggleHostSelection(id, !this.selectedIds().has(id));
    const range = visible.slice(Math.min(start, end), Math.max(start, end) + 1);
    this.updateRows(range, !this.selectedIds().has(id));
  }
  selectVisible(checked: boolean) {
    if (this.busy()) return;
    this.rangeAnchor = '';
    this.updateRows(this.filtered().map(host => host.id), checked);
  }
  clearRows() { this.rangeAnchor = ''; if (this.groupEditing()) this.groupMembers.set([]); else this.selection.clear(); }
  editGroup(group?: HostGroup) {
    this.rangeAnchor = '';
    this.groupEditId.set(group?.id ?? null);
    this.groupName.set(group?.name ?? '');
    this.groupTag.set(group?.matchingTag ?? '');
    this.groupMembers.set([...(group?.memberIds ?? this.selectedHostIds())]);
    if (group) {
      this.chooseGroup('');
      this.search.set('');
    }
    this.editing.set(false);
    this.groupEditing.set(true);
    afterNextRender(() => {
      const input = this.element.nativeElement.querySelector<HTMLInputElement>('#group-name');
      input?.focus(); input?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
    }, { injector: this.injector });
  }
  toggleHostSelection(id: string, checked: boolean) {
    if (this.busy() || (this.groupEditing() && this.groupTag().trim())) return;
    this.rangeAnchor = id;
    this.updateRows([id], checked);
  }
  private updateRows(rows: string[], checked: boolean) {
    if (this.groupEditing() && this.groupTag().trim()) return;
    if (this.groupEditing()) {
      const changed = new Set(rows);
      this.groupMembers.update(ids => checked ? [...new Set([...ids, ...rows])] : ids.filter(member => !changed.has(member)));
    } else this.selection.select(rows, checked);
  }
  async saveGroup() {
    if (!this.groupName().trim()) return;
    await this.perform(async () => {
      const tag = this.groupTag().trim();
      const group = await (tag ? this.automation.save(this.groupEditId(), this.groupName().trim(), [], tag)
        : this.automation.save(this.groupEditId(), this.groupName().trim(), this.groupMembers()));
      this.groups.update(groups => [...groups.filter(g => g.id !== group.id), group]);
      this.chooseGroup(group.id);
      this.groupEditing.set(false);
      this.status.set('Group saved.');
      await this.router.navigateByUrl('/groups');
    });
  }
  readonly systemInfo = inject(HostsService).systemInfo;
  readonly hostnameEdits = signal<Record<string, { value: string; editing: boolean; pending: boolean; message: string; error: string; logs: string }>>({});

  editHostname(host: Host) {
    if (this.hostnameEdits()[host.id]?.pending) return;
    this.hostnameEdits.update(edits => ({ ...edits, [host.id]: {
      value: this.systemInfo()[host.id]?.hostname ?? '', editing: true, pending: false, message: '', error: '', logs: '',
    } }));
    afterNextRender(() => {
      const input = this.element.nativeElement.querySelector<HTMLInputElement>(`[id="hostname-${host.id}"]`);
      input?.focus(); input?.select();
    }, { injector: this.injector });
  }

  hostnameValue(id: string, value: string) {
    this.hostnameEdits.update(edits => ({ ...edits, [id]: { ...edits[id], value } }));
  }

  cancelHostname(id: string) {
    if (this.hostnameEdits()[id]?.pending) return;
    this.hostnameEdits.update(edits => ({ ...edits, [id]: { ...edits[id], editing: false, error: '' } }));
  }

  async saveHostname(host: Host) {
    const edit = this.hostnameEdits()[host.id];
    if (!edit?.editing || edit.pending) return;
    const hostname = edit.value.trim();
    const update = (patch: Partial<typeof edit>) => this.hostnameEdits.update(edits => ({ ...edits, [host.id]: { ...edits[host.id], ...patch } }));
    if (!hostname || hostname.length > 64 || !hostname.split('.').every(label => label.length <= 63 && /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/.test(label))) {
      update({ error: 'Use up to 64 lowercase letters, digits, hyphens or dots. Each label must start and end with a letter or digit.' });
      return;
    }
    if (hostname === this.systemInfo()[host.id]?.hostname) { this.cancelHostname(host.id); return; }
    update({ pending: true, error: '', message: 'Changing hostname through Ansible…' });
    try {
      const review = await this.service.review(host.id, { kind: 'setHostname', hostname });
      if (this.destroyRef.destroyed) return;
      if (review.host.id !== host.id || JSON.stringify(review.host.settings) !== JSON.stringify(host.settings)) throw new Error('Host settings changed. Open the editor again.');
      let job = await this.service.start(review.id, this.terminal());
      while (!this.destroyRef.destroyed) {
        if (job.hostId !== host.id || job.id !== review.id) throw new Error('Hostname operation does not match this host. Refresh to check its hostname.');
        update({ logs: job.logs ?? '' });
        if (job.state !== 'running') break;
        await new Promise(resolve => setTimeout(resolve, 1000));
        if (this.destroyRef.destroyed) return;
        job = await this.service.operation(host.id, review.id);
      }
      if (this.destroyRef.destroyed) return;
      if (job.state !== 'succeeded') throw new Error(job.message);
      const system = job.overview?.sections.find(section => section.id === 'system' && section.status === 'ok' && !section.truncated);
      const detected = system?.output.split('\n').find(line => line.startsWith('Hostname:'))?.slice('Hostname:'.length).trim();
      if (detected !== hostname) throw new Error('Hostname change could not be verified. Refresh before retrying.');
      const current = this.hosts().find(item => item.id === host.id);
      if (!current || JSON.stringify(current.settings) !== JSON.stringify(host.settings)) return;
      this.systemInfo.update(info => info[host.id] ? { ...info, [host.id]: { ...info[host.id], hostname: detected, pending: false } } : info);
      update({ editing: false, message: `Hostname changed to ${detected}.` });
    } catch (error) {
      if (!this.destroyRef.destroyed) update({ error: String(error), message: '' });
    } finally {
      if (!this.destroyRef.destroyed) update({ pending: false });
    }
  }
  private systemTimer?: ReturnType<typeof setInterval>;
  readonly profile = signal<RefreshProfile>(this.preferences.profile);
  readonly sort = signal(this.preferences.sort);
  readonly availableColumns = availableColumns;
  readonly columns = signal(this.preferences.columns);

  toggleColumn(column: string) {
    this.columns.update(current => current.includes(column)
      ? current.filter(item => item !== column) : [...current, column]);
  }

  resetColumns() { this.columns.set(defaultColumns); }

  uptime(seconds?: number | null) {
    if (seconds == null) return 'Unknown';
    return Math.floor(seconds / 86400) + 'd ' + Math.floor(seconds / 3600 % 24) + 'h ' + Math.floor(seconds / 60 % 60) + 'm';
  }

  readonly layout = signal<'cards' | 'list'>(this.preferences.layout);
  readonly inventoryPage = signal(0);
  readonly triageViews = inject(TriageViews);
  readonly currentTriageView = signal('');
  readonly triageViewName = signal('');
  readonly triageViewError = signal('');
  readonly expandedInfo = signal<ReadonlySet<string>>(new Set());

  toggleInfo(id: string) {
    this.expandedInfo.update(current => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }
  readonly shortcuts = [
    { tab: 'system', label: 'Overview', path: 'M4 4h16v12H4z M8 20h8 M12 16v4' },
    { tab: 'services', label: 'Services', path: 'M4 5h16v5H4z M4 14h16v5H4z M7 7.5h.01 M7 16.5h.01' },
    { tab: 'processes', label: 'Processes', path: 'M3 12h4l3-8 4 16 3-8h4' },
    { tab: 'accounts', label: 'Accounts', path: 'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2 M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8 M17 4a4 4 0 0 1 0 8 M22 21v-2a4 4 0 0 0-3-3.87' },
  ];
  readonly service = inject(HostsService);
  readonly portScans = inject(PortScans);
  private readonly fb = inject(FormBuilder);
  readonly hosts = this.selection.hosts;
  readonly identities = signal<IdentityOptions>({ agentIdentities: [], keyFiles: [], agentError: null, keyError: null });
  readonly terminals = signal<Terminal[]>([]);
  readonly terminal = signal('');
  readonly search = signal(this.preferences.search);
  readonly busy = signal(false);
  readonly loaded = signal(false);
  readonly error = signal('');
  readonly status = signal('');
  readonly editing = signal(false);
  readonly editId = signal<string | null>(null);
  readonly deleting = signal<Host | null>(null);
  readonly attentionOnly = signal(this.preferences.attentionOnly);
  private readonly healthClock = signal(Date.now());
  readonly comparing = signal(false);
  readonly healthByHost = computed(() => new Map(this.hosts().map(host => {
    const info = this.systemInfo()[host.id];
    const health = info?.settings === connectionKey(host) ? info.health : undefined;
    const stale = !!health && (this.controllerOffline() || !!info.error || this.healthClock() - health.collectedAt * 1000 > 120_000);
    const attention = !!health && (health.disk.low.length > 0 || (health.failedServices ?? 0) > 0 || health.rebootRequired === true);
    const unknown = !health || stale || !health.disk.complete || health.failedServices == null || health.rebootRequired == null;
    return [host.id, { health, stale, attention, unknown }];
  })));
  readonly attentionCount = computed(() => [...this.healthByHost().values()].filter(item => item.attention).length);
  readonly unknownHealthCount = computed(() => [...this.healthByHost().values()].filter(item => item.unknown).length);
  observationStatus(system: HostSystemInfo) {
    if (this.controllerOffline()) return system.updatedAt ? 'Last known' : 'Waiting for connection';
    if (system.pending) return system.updatedAt ? 'Refreshing' : 'Detecting';
    if (!system.updatedAt) return 'Unavailable';
    if (system.error || this.healthClock() - system.updatedAt >= 120_000) return 'Stale';
    return 'Verified';
  }

  readonly tagFilter = signal('');
  readonly pingFilter = signal('');
  readonly availableTags = computed(() => [...new Set([
    ...this.hosts().flatMap(host => host.settings.tags ?? []), this.tagFilter(),
  ].filter(Boolean))].sort());
  readonly filtered = computed(() => {
    const search = this.search().trim().toLowerCase();
    const group = this.group();
    const overlap = this.overlap();
    return this.hosts().filter(h => {
      return (!this.attentionOnly() || this.healthByHost().get(h.id)?.attention)
        && (!group || group.memberIds.includes(h.id))
        && (!overlap || overlap.memberIds.includes(h.id))
        && (!this.tagFilter() || h.settings.tags?.includes(this.tagFilter()))
        && (!this.pingFilter() || this.pingStatuses().get(h.id)?.outcome === this.pingFilter());
    }).filter(({ settings: h }) => `${h.name} ${h.address} ${h.username}`.toLowerCase().includes(search)).sort((a, b) => {
      const key = this.sort() as 'name' | 'address' | 'username';
      return a.settings[key].localeCompare(b.settings[key], undefined, { numeric: true, sensitivity: 'base' });
    });
  });
  readonly comparison = computed(() => this.selection.selectedHosts().map(host => this.observation(host)));

  private observation(host: Host) {
    const cached = this.systemInfo()[host.id];
    const info = cached?.settings === connectionKey(host) ? cached : undefined;
    const health = this.healthByHost().get(host.id);
    return {
      name: host.settings.name,
      os: info?.name || null,
      kernel: info?.kernel || null,
      uptimeSeconds: info?.uptimeSeconds ?? null,
      observedAt: info?.updatedAt ? new Date(info.updatedAt).toISOString() : null,
      freshness: info ? this.observationStatus(info) : 'Unavailable',
      health: health?.stale ? 'Stale' : health?.attention ? 'Needs attention' : !health || health.unknown ? 'Unavailable' : 'Healthy',
      healthObservedAt: health?.health ? new Date(health.health.collectedAt * 1000).toISOString() : null,
    };
  }

  readonly reportRows = computed(() => this.filtered().map(host => {
    const row = this.observation(host);
    return { ...row, name: reportText(row.name), os: row.os && reportText(row.os), kernel: row.kernel && reportText(row.kernel) };
  }));

  exportHealth(format: 'json' | 'csv') {
    const hosts = this.reportRows();
    if (format === 'json') {
      downloadJson('admin-tower-inventory-health.json', { schemaVersion: 1, exportedAt: new Date().toISOString(), hosts });
      return;
    }
    const columns = ['name', 'os', 'kernel', 'uptimeSeconds', 'observedAt', 'freshness', 'health', 'healthObservedAt'] as const;
    const quote = (value: string | number | null) => {
      const field = String(value ?? '');
      const safe = /^\s*[=+@-]|^[\t\r\n]/.test(field) ? "'" + field : field;
      return '"' + safe.replace(/"/g, '""') + '"';
    };
    const rows = [columns.join(','), ...hosts.map(host => columns.map(column => quote(host[column])).join(','))];
    downloadBlob('admin-tower-inventory-health.csv', new Blob([rows.join('\r\n') + '\r\n'], { type: 'text/csv;charset=utf-8' }));
  }
  readonly inventoryLastPage = computed(() => Math.max(0, Math.ceil(this.filtered().length / INVENTORY_WINDOW) - 1));
  readonly inventoryPageIndex = computed(() => Math.min(this.inventoryPage(), this.inventoryLastPage()));
  readonly inventoryFirst = computed(() => this.inventoryPageIndex() * INVENTORY_WINDOW);
  readonly mountedHosts = computed(() => this.filtered().slice(this.inventoryFirst(), this.inventoryFirst() + INVENTORY_WINDOW));

  moveInventoryPage(step: number) {
    this.inventoryPage.set(Math.max(0, Math.min(this.inventoryLastPage(), this.inventoryPageIndex() + step)));
    afterNextRender(() => {
      this.element.nativeElement.querySelector<HTMLElement>('.host-list')?.focus();
    }, { injector: this.injector });
  }
  applyTriageView(name: string) {
    const view = this.triageViews.views().find(item => item.name === name);
    this.currentTriageView.set(view?.name ?? '');
    this.tagFilter.set(view?.tag ?? '');
    this.pingFilter.set(view?.ping ?? '');
    this.search.set(view?.search ?? '');
    this.attentionOnly.set(view?.attentionOnly ?? false);
    this.sort.set(view?.sort ?? 'name');
    this.columns.set(inventoryColumns(view?.columns));
    this.layout.set(view?.layout ?? 'list');
    this.inventoryPage.set(0);
  }
  saveTriageView() {
    const sort = this.sort();
    const name = this.triageViewName().trim();
    const saved = this.triageViews.save({ name, tag: this.tagFilter(), ping: this.pingFilter(), search: this.search().slice(0, 256),
      attentionOnly: this.attentionOnly(), sort: sort === 'address' || sort === 'username' ? sort : 'name', columns: this.columns(), layout: this.layout() });
    this.triageViewError.set(saved ? '' : 'Use a new name. You can save up to 20 views.');
    if (saved) {
      this.currentTriageView.set(name.slice(0, 60));
      this.triageViewName.set('');
    }
  }
  deleteTriageView() {
    this.triageViews.delete(this.currentTriageView());
    this.currentTriageView.set('');
  }
  readonly checkKind = signal<'' | 'service' | 'http'>('');
  readonly checkTarget = signal('');
  readonly bulkTag = signal('');
  readonly addingTag = signal(true);
  readonly tagReview = computed(() => {
    const tag = this.bulkTag().trim();
    if (!/^[a-z0-9_-]{1,32}$/.test(tag)) return null;
    const add = this.addingTag();
    const rows = this.hosts().filter(host => this.selectedIds().has(host.id)).map(host => {
      const tags = host.settings.tags ?? [];
      const skip = tags.includes(tag) === add ? 'No change' : add && tags.length >= 20 ? 'Tag limit reached' : '';
      return { host, skip };
    });
    const rules = this.groups().filter(group => group.matchingTag === tag)
      .map(group => [group.id, group.name] as [string, string]);
    return { rows, rules, add, tag, changes: rows.filter(row => !row.skip).map(row => row.host) };
  });
  async applyTag() {
    const review = this.tagReview();
    if (this.groupEditing() || this.editing() || !review?.changes.length) return;
    await this.perform(async () => {
      const result = await this.service.editTag(review.changes, review.tag, review.add, review.rules);
      const applied = new Map(result.map(host => [host.id, host]));
      this.hosts.update(hosts => hosts.map(host => applied.get(host.id) ?? host));
      this.refreshTagGroups();
      const skipped = review.rows.filter(row => !applied.has(row.host.id));
      const details = skipped.map(row => row.host.settings.name + ' (' + (row.skip || 'changed or removed, refresh inventory') + ')');
      this.status.set('Tag ' + review.tag + ' · Applied ' + applied.size + ' · Skipped ' + skipped.length +
        (details.length ? ' — ' + details.join(', ') : ''));
      this.bulkTag.set('');
    });
  }

  readonly hostTags = signal('');
  readonly maintenanceExclusion = signal('');
  readonly maintenanceNote = signal('');
  readonly consoleUrl = signal('');
  readonly jumpEnabled = signal(false);
  readonly jumpAddress = signal('');
  readonly jumpUsername = signal('');
  readonly jumpPort = signal(22);
  readonly jumpKind = signal<'agent' | 'keyFile'>('agent');
  readonly jumpIdentity = signal('');
  readonly form = this.fb.nonNullable.group({
    name: ['', [Validators.required, Validators.maxLength(120)]],
    address: ['', Validators.required],
    username: ['', [Validators.required, Validators.pattern(/^[a-zA-Z0-9_.][a-zA-Z0-9_.-]{0,63}$/)]],
    port: [22, [Validators.required, Validators.min(1), Validators.max(65535), Validators.pattern(/^\d+$/)]],
    kind: this.fb.nonNullable.control<'agent' | 'keyFile'>('agent'),
    identity: ['', Validators.required],
  });

  constructor() {
    effect(() => {
      const saved = {
        profile: this.profile(), sort: this.sort(), columns: this.columns(), layout: this.layout(), search: this.search().slice(0, 256),
        attentionOnly: this.attentionOnly(),
      };
      try { localStorage.setItem(INVENTORY_PREFERENCES, JSON.stringify(saved)); }
      catch { /* The current view remains usable with storage disabled. */ }
    });
    effect(() => {
      const result = this.rowReboot()?.results[0];
      if (result?.state === 'successful') {
        untracked(() => {
          const host = this.hosts().find(item => item.id === result.host.id);
          if (host) this.queueSystemInfo([host]);
        });
      }
    });
    const seen = new Map<string, string>();
    effect(() => {
      const results = this.selection.pingResults();
      untracked(() => {
        for (const [id, result] of results) {
          const signature = JSON.stringify(result);
          if (seen.get(id) === signature) continue;
          seen.set(id, signature);
          const host = this.hosts().find(host => host.id === id);
          if (host && result.outcome === 'successful' && !this.systemInfo()[id]?.pending) this.queueSystemInfo([host]);
        }
      });
    });
    this.route.queryParamMap?.pipe(takeUntilDestroyed()).subscribe(params => {
      this.groupId.set(params.get('group') ?? '');
      this.overlapId.set(params.get('overlap') ?? '');
    });
    const offline = () => this.networkChanged(false);
    const online = () => this.networkChanged(true);
    window.addEventListener('offline', offline);
    window.addEventListener('online', online);
    this.destroyRef.onDestroy(() => {
      window.removeEventListener('offline', offline);
      window.removeEventListener('online', online);
    });
    this.destroyRef.onDestroy(() => { this.systemQueue = []; clearInterval(this.systemTimer); clearTimeout(this.pingTimer); ++this.pingRevision; });
  }

  copyInfo(host: Host, label: string, value: string | number) {
    const copied = this.clipboard.copy(String(value));
    this.snackBar.open(copied ? `${label} copied for ${host.settings.name}.` : 'Could not copy. Select the value and copy it manually.', 'Dismiss', { duration: 3000 });
  }

  private queueSystemInfo(hosts: Host[]) {
    this.healthClock.set(Date.now());
    if (this.controllerOffline()) return;
    hosts = hosts.filter(host => !this.activeSystemRequests.has(JSON.stringify([host.id, connectionKey(host)])));
    if (!hosts.length) return;
    this.systemInfo.update(current => ({
      ...current,
      ...Object.fromEntries(hosts.map(host => {
        const settings = connectionKey(host);
        const previous = current[host.id]?.settings === settings ? current[host.id] : undefined;
        return [host.id, { name: previous?.name ?? '', hostname: previous?.hostname ?? '', kernel: previous?.kernel ?? '',
          uptimeSeconds: previous?.uptimeSeconds, updatedAt: previous?.updatedAt ?? 0, settings, health: previous?.health, kernelInventory: previous?.kernelInventory, pending: true, error: previous?.error ?? '' }];
      })),
    }));
    const ids = new Set(hosts.map(host => host.id));
    this.systemQueue = [...this.systemQueue.filter(host => !ids.has(host.id)), ...hosts];
    this.inspectNext();
  }

  refreshHostFacts(host: Host) {
    if (this.systemInfo()[host.id]?.pending) return;
    this.queueSystemInfo([host]);
  }

  private cancelObsoleteSystemProbes() {
    const revisions = new Map(this.hosts().map(host => [host.id, connectionKey(host)]));
    this.systemInfo.update(info => Object.fromEntries(Object.entries(info).filter(([id, entry]) => revisions.get(id) === entry.settings)));
    this.systemQueue = this.systemQueue.filter(host => revisions.get(host.id) === connectionKey(host));
    for (const [id, retry] of this.retries) {
      if (revisions.get(id) !== retry.settings) this.retries.delete(id);
    }
  }

  private inspectNext() {
    if (this.destroyRef.destroyed || this.controllerOffline()) return;
    if (this.activeInspections < SYSTEM_INSPECTION_LIMIT && this.systemQueue.length) {
      const visible = document.visibilityState === 'hidden' ? new Set<string>() :
        new Set([...this.element.nativeElement.querySelectorAll<HTMLElement>('[data-inventory-host]')]
          .filter(row => {
            const bounds = row.getBoundingClientRect();
            return bounds.height > 0 && bounds.bottom > 0 && bounds.top < window.innerHeight;
          })
          .flatMap(row => row.dataset['inventoryHost'] ?? []));
      const selected = this.selectedIds();
      const priority = (host: Host) => selected.has(host.id) ? 0 : visible.has(host.id) ? 1 : 2;
      this.systemQueue.sort((left, right) => priority(left) - priority(right));
    }
    while (this.activeInspections < SYSTEM_INSPECTION_LIMIT && this.systemQueue.length) {
      const host = this.systemQueue.shift()!;
      if (!this.hosts().some(saved => saved.id === host.id && connectionKey(saved) === connectionKey(host))) continue;
      ++this.activeInspections;
      this.activeSystemRequests.add(JSON.stringify([host.id, connectionKey(host)]));
      void this.loadSystemInfo(host);
    }
  }

  private async loadSystemInfo(host: Host) {
    const revision = this.networkRevision;
    const pending = this.systemInfo()[host.id];
    const current = () => !this.destroyRef.destroyed && this.hosts().some(saved => saved.id === host.id && connectionKey(saved) === connectionKey(host)) && this.systemInfo()[host.id] === pending;
    try {
      const overview = await this.service.system(host);
      if (!current()) return;
      if (overview.target && (overview.target.id !== host.id || connectionKey(overview.target) !== connectionKey(host))) {
        throw new Error('Host settings changed. Refresh the inventory to retry.');
      }
      const system = overview.sections.find(section => section.id === 'system' && section.status === 'ok');
      if (!system || system.truncated) throw new Error('System information is unavailable. Open Overview for details.');
      const value = (prefix: string) => system.output.split('\n').find(line => line.startsWith(prefix))?.slice(prefix.length).trim().replace(/^["']|["']$/g, '') ?? '';
      const name = value('PRETTY_NAME=') || [value('NAME='), value('VERSION_ID=')].filter(Boolean).join(' ');
      if (!name) throw new Error('The host did not report an OS name. Open Overview for details.');
      const rawUptime = value('UptimeSeconds:');
      const uptime = rawUptime ? Number(rawUptime) : NaN;
      this.healthClock.set(Date.now());
      this.retries.delete(host.id);
      this.systemInfo.update(info => ({ ...info, [host.id]: { ...pending, name,
        hostname: value('Hostname:') || pending.hostname, kernel: value('Kernel:') || pending.kernel,
        uptimeSeconds: Number.isFinite(uptime) && uptime >= 0 ? Math.floor(uptime) : undefined,
        updatedAt: overview.collectedAt ? overview.collectedAt * 1000 : Date.now(), health: overview.health, kernelInventory: overview.kernelInventory ?? pending.kernelInventory, pending: false, error: '' } }));
    } catch (error) {
      if (!current()) return;
      const failures = (this.retries.get(host.id)?.failures ?? 0) + 1;
      const delay = Math.min(300000, 15000 * 2 ** Math.min(failures - 1, 5));
      this.retries.set(host.id, { settings: connectionKey(host), failures, next: Date.now() + delay });
      this.systemInfo.update(info => ({ ...info, [host.id]: {
        ...pending, pending: false,
        error: error instanceof Error ? error.message : typeof error === 'string' ? error : 'Could not inspect this host. Open Overview for details.',
      } }));
    } finally {
      --this.activeInspections;
      this.activeSystemRequests.delete(JSON.stringify([host.id, connectionKey(host)]));
      if (!this.destroyRef.destroyed && !this.controllerOffline() && revision !== this.networkRevision &&
          !this.systemInfo()[host.id]?.pending && this.hosts().some(saved => saved.id === host.id &&
            connectionKey(saved) === connectionKey(host))) {
        this.queueSystemInfo([host]);
      }
      this.inspectNext();
    }
  }

  async ngOnInit() {
    if (!this.service.desktop) return;
    await this.refresh();
    if (this.destroyRef.destroyed) return;
    this.systemTimer = setInterval(() => {
      this.healthClock.set(Date.now());
      if (document.visibilityState === 'hidden') return;
      this.queueSystemInfo(this.hosts().filter(host => {
        const info = this.systemInfo()[host.id];
        const retry = this.retries.get(host.id);
        if (retry && retry.settings === connectionKey(host) && Date.now() < retry.next) return false;
        return !info?.pending && (!info?.name || !!info.error || Date.now() - info.updatedAt >= refreshSeconds[this.profile()] * 1000);
      }));
    }, 15000);
    const params = this.route.snapshot.queryParamMap;
    this.groupId.set(params.get('group') ?? '');
    this.overlapId.set(params.get('overlap') ?? '');
    const edit = params.get('editGroup');
    if (edit === 'new') this.editGroup();
    else if (edit) {
      const group = this.groups().find(group => group.id === edit);
      if (group) this.editGroup(group); else this.error.set('This group no longer exists. Return to Groups and refresh.');
    }
  }

  async refresh() {
    void this.refreshPing();
    await this.perform(async () => {
      const hostRequest = this.service.list(true).then(hosts => {
        if (this.destroyRef.destroyed) return;
        this.hosts.set(hosts);
        this.loaded.set(true);
        this.cancelObsoleteSystemProbes();
        this.queueSystemInfo(hosts);
      });
      const [, identities, terminals, groups] = await Promise.all([hostRequest, this.service.identities(), this.service.terminals(), this.automation.groups()]);
      if (this.destroyRef.destroyed) return;
      this.groups.set(groups);
      if (!groups.some(g => g.id === this.groupId())) this.groupId.set('');
      this.identities.set(identities);
      this.terminals.set(terminals);
      if (!terminals.some(t => t.id === this.terminal())) this.terminal.set(terminals[0]?.id ?? '');
    });
  }

  edit(host?: Host) {
    this.error.set('');
    this.status.set('');
    this.editId.set(host?.id ?? null);
    const auth = host?.settings.authentication;
    this.checkKind.set(host?.settings.maintenanceCheck?.kind ?? '');
    this.checkTarget.set(host?.settings.maintenanceCheck?.target ?? '');
    this.hostTags.set(host?.settings.tags?.join(', ') ?? '');
    this.maintenanceExclusion.set(host?.settings.maintenanceExclusion ?? '');
    this.maintenanceNote.set(host?.settings.maintenanceNote ?? '');
    this.consoleUrl.set(host?.settings.consoleUrl ?? '');
    const jump = host?.settings.jumpHost;
    this.jumpEnabled.set(!!jump);
    this.jumpAddress.set(jump?.address ?? '');
    this.jumpUsername.set(jump?.username ?? '');
    this.jumpPort.set(jump?.port ?? 22);
    this.jumpKind.set(jump?.authentication.kind ?? 'agent');
    this.jumpIdentity.set(jump?.authentication.kind === 'agent' ? jump.authentication.fingerprint : jump?.authentication.filename ?? '');
    this.form.reset({
      name: host?.settings.name ?? '', address: host?.settings.address ?? '',
      username: host?.settings.username ?? '', port: host?.settings.port ?? 22,
      kind: auth?.kind ?? 'agent', identity: auth?.kind === 'agent' ? auth.fingerprint : auth?.filename ?? '',
    });
    this.editing.set(true);
    this.groupEditing.set(false);
    this.deleting.set(null);
    afterNextRender(() => {
      const input = this.element.nativeElement.querySelector<HTMLInputElement>('input[formControlName="name"]');
      input?.focus(); input?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
    }, { injector: this.injector });
  }

  async recheckIdentities() {
    await this.perform(async () => {
      const result = await this.service.identities();
      this.identities.set(result);
      this.status.set(result.agentError || 'SSH agent rechecked. Loaded identities: ' + result.agentIdentities.length);
    });
  }

  identityUnavailable(): boolean {
    const { kind, identity } = this.form.getRawValue();
    return !!identity && (kind === 'agent'
      ? !this.identities().agentIdentities.some(i => i.fingerprint === identity)
      : !this.identities().keyFiles.includes(identity));
  }

  private refreshTagGroups() {
    this.groups.update(groups => groups.map(group => {
      const tag = group.matchingTag;
      return tag
        ? { ...group, memberIds: this.hosts().filter(entry => entry.settings.tags?.includes(tag)).map(entry => entry.id) }
        : group;
    }));
  }

  duplicateEndpoints() {
    const { address, port } = this.form.getRawValue();
    const normalize = (raw: string) => {
      const value = raw.trim().toLowerCase().replace(/\.$/, '');
      if (!value.includes(':')) return value;
      try {
        const ip = new URL('http://[' + value + ']').hostname;
        const mapped = /^\[::ffff:([a-f0-9]+):([a-f0-9]+)\]$/.exec(ip);
        return mapped ? mapped.slice(1).flatMap(word => {
          const n = parseInt(word, 16);
          return [n >> 8, n & 255];
        }).join('.') : ip;
      } catch { return value; }
    };
    const key = normalize(address);
    return this.hosts().filter(host => host.id !== this.editId() &&
      host.settings.port === port && normalize(host.settings.address) === key);
  }

  async save() {
    if (this.form.invalid) { this.form.markAllAsTouched(); return; }
    const { name, address, username, port, kind, identity } = this.form.getRawValue();
    const checkKind = this.checkKind();
    const target = this.checkTarget().trim();
    const tags = [...new Set(this.hostTags().split(',').map(tag => tag.trim()).filter(Boolean))];
    if (checkKind && !target) { this.error.set('Enter an application health check target.'); return; }
    const jumpKind = this.jumpKind();
    const jumpIdentity = this.jumpIdentity();
    const jumpHost = this.jumpEnabled() ? {
      address: this.jumpAddress().trim(), username: this.jumpUsername().trim(), port: this.jumpPort(),
      authentication: jumpKind === 'agent' ? { kind: jumpKind, fingerprint: jumpIdentity } : { kind: jumpKind, filename: jumpIdentity },
    } as const : undefined;
    if (jumpHost && (!jumpHost.address || !jumpHost.username || !jumpIdentity ||
      !Number.isInteger(jumpHost.port) || jumpHost.port < 1 || jumpHost.port > 65535)) {
      this.error.set('Enter the jump host address, username, port and SSH identity.'); return;
    }
    await this.perform(async () => {
      const host = await this.service.save(this.editId(), {
        name: name.trim(), address: address.trim(), username: username.trim(), port,
        authentication: kind === 'agent' ? { kind, fingerprint: identity } : { kind, filename: identity },
        ...(tags.length ? { tags } : {}),
        ...(this.maintenanceExclusion().trim() ? { maintenanceExclusion: this.maintenanceExclusion().trim() } : {}),
        ...(this.maintenanceNote().trim() ? { maintenanceNote: this.maintenanceNote().trim() } : {}),
        ...(this.consoleUrl().trim() ? { consoleUrl: this.consoleUrl().trim() } : {}),
        ...(jumpHost ? { jumpHost } : {}),
        ...(checkKind ? { maintenanceCheck: { kind: checkKind, target } } : {}),
      });
      this.hosts.update(hosts => this.editId() ? hosts.map(h => h.id === host.id ? host : h) : [...hosts, host]);
      this.refreshTagGroups();
      this.cancelObsoleteSystemProbes();
      this.editing.set(false);
      this.status.set('Host saved.');
      this.queueSystemInfo([host]);
    });
  }

  async remove(host: Host) {
    await this.perform(async () => {
      await this.service.delete(host.id);
      this.hosts.update(hosts => hosts.filter(h => h.id !== host.id));
      this.groups.update(groups => groups.map(g => ({ ...g, memberIds: g.memberIds.filter(id => id !== host.id) })));
      this.selectedHostIds.update(ids => ids.filter(id => id !== host.id));
      this.cancelObsoleteSystemProbes();
      this.systemInfo.update(info => {
        const remaining = { ...info };
        delete remaining[host.id];
        return remaining;
      });
      this.deleting.set(null);
      if (this.editId() === host.id) this.editing.set(false);
      this.status.set('Host removed from inventory.');
    });
  }

  async connect(host: Host) {
    await this.perform(async () => {
      await this.service.connect(host.id, this.terminal());
      this.status.set(`Terminal launched for ${host.settings.name}. Check the terminal for SSH authentication and connection status.`);
    });
  }

  private async perform(action: () => Promise<void>) {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    this.status.set('');
    try { await action(); }
    catch (error) { this.error.set(error instanceof Error ? error.message : typeof error === 'string' ? error : 'The operation failed. Please retry.'); }
    finally { this.busy.set(false); }
  }
}
