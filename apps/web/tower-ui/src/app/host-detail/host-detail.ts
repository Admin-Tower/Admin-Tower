import { savedCapacity, Trends, updateCapacity } from './capacity-history';
import { failedUnits, observationKey, recordFailures } from './service-history';
import { reportText } from '../report-fields';
import { downloadJson } from '../download-json';
import { MAINTENANCE_ACTIONS, MaintenanceEntry, recoveryEvidence } from '../automation/maintenance-entry';
import { afterNextRender, Component, HostListener, DestroyRef, Injector, computed, effect, inject, signal } from '@angular/core';
import { DOCUMENT, DatePipe } from '@angular/common';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { MatButtonModule } from '@angular/material/button';
import { invoke } from '@tauri-apps/api/core';
import { LiveHtop } from './live-htop/live-htop';
import { Accounts } from './accounts/accounts';
import { Firewall } from './firewall/firewall';
import { InspectionTable } from './inspection-table/inspection-table';
import { ActionReview, connectionKey, Host, HostAction, EvidenceKind, HostEvidence, HostOperation, HostOverview, HostSection, HostsService, Terminal } from '../hosts/hosts.service';
import { listenerEvidence } from './firewall/firewall-data';
import { AutomationRunner } from '../automation/automation-runner.service';
import { QuickReboot } from '../automation/reboot/quick-reboot.service';

export function clockEstimate(remote: number | undefined, start: number, end: number, elapsed: number): HostEvidence {
  const label = 'Host clock relative to this desktop';
  if (!remote || !Number.isSafeInteger(remote) || remote > 8640000000000000 || remote < 0 ||
      end < start || Math.abs(end - start - elapsed) > 250) {
    return { label, available: false, text: 'Invalid timestamp or controller time changed. Retry the observation.' };
  }
  const offset = Math.round(remote - (start + end) / 2);
  const uncertainty = Math.ceil((end - start) / 2) + 1;
  return { label, available: true, text: 'Host observation · ' + new Date(remote).toISOString() +
    '\nEstimated skew · ' + (offset > 0 ? '+' : '') + offset + ' ms (±' + uncertainty + ' ms including Ansible transit)' };
}

interface DiskUsage {
  entries: { name: string; bytes: number }[];
  partial: boolean;
  skipped: number;
}

@Component({
  selector: 'tower-host-detail',
  imports: [DatePipe, RouterLink, FormsModule, MatButtonModule, InspectionTable, Firewall, Accounts, LiveHtop],
  templateUrl: './host-detail.html', styleUrl: './host-detail.scss',
})
export class HostDetail {
  readonly service = inject(HostsService);
  readonly runner = inject(AutomationRunner);
  readonly quickReboots = inject(QuickReboot);
  private readonly destroyRef = inject(DestroyRef);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  readonly hosts = signal<Host[]>([]);
  readonly visited = signal(new Set<string>(['system']));
  readonly refreshing = signal(false);
  readonly refreshInterval = signal(15);
  private refreshTimer?: ReturnType<typeof setTimeout>;
  private refreshRevision = 0;
  readonly connectionStatus = signal('');
  private returnFocus: HTMLElement | null = null;
  readonly host = signal<Host | null>(null);
  readonly quickPingStatus = computed(() => {
    const host = this.host();
    if (!host) return null;
    if (this.runner.quickPending().has(host.id)) return 'Checking';
    const result = this.runner.selection.pingResults().get(host.id);
    if (!result || connectionKey(result.host) !== connectionKey(host)) return null;
    return ({ successful: 'Passed', unreachable: 'Unreachable', failed: 'Failed',
      cancelled: 'Cancelled', waiting: 'Waiting', 'timed-out': 'Timed out' })[result.outcome];
  });
  readonly quickRebootStatus = computed(() => {
    const host = this.host();
    const target = this.quickReboots.rebootHost();
    return host && target?.id === host.id && connectionKey(target) === connectionKey(host)
      ? this.quickReboots.rebootFeedback() : null;
  });
  readonly runbook = signal<{unit: string; key: string; text: string; status: string} | null>(null);
  private bookRevision = 0;
  async openRunbook(unit: string) {
    const host = this.host();
    if (!host || !this.units().includes(unit)) return;
    const revision = ++this.bookRevision;
    try {
      const key = 'admin-tower.runbook.v1.' + await observationKey(host) + ':' + unit;
      if (revision !== this.bookRevision || this.host()?.id !== host.id) return;
      this.runbook.set({ unit, key, text: localStorage.getItem(key) ?? '', status: '' });
      afterNextRender(() => this.document.getElementById('runbook-note')?.focus(), { injector: this.injector });
    } catch { this.error.set('Local runbook storage unavailable.'); }
  }
  saveRunbook(text: string) {
    const book = this.runbook();
    if (!book || text.length > 4000) return;
    try {
      if (text.trim()) localStorage.setItem(book.key, text);
      else localStorage.removeItem(book.key);
      this.runbook.set({ ...book, text, status: text.trim() ? 'Runbook saved locally.' : 'Runbook removed.' });
    } catch { this.runbook.set({ ...book, text, status: 'Could not save this runbook locally.' }); }
  }
  readonly serviceChanges = signal<ReturnType<typeof recordFailures>>(null);
  private failureRevision = 0;
  private async compareServices(snapshot: HostOverview) {
    const revision = ++this.failureRevision;
    const host = snapshot.target ?? this.host();
    const sample = failedUnits(snapshot);
    this.serviceChanges.set(null);
    if (!host || !sample || host.id !== this.host()?.id) return;
    try {
      const key = await observationKey(host);
      if (revision === this.failureRevision && !this.destroyRef.destroyed) {
        this.serviceChanges.set(recordFailures(key, sample));
      }
    } catch { /* Comparison is optional when secure local storage is unavailable. */ }
  }
  readonly maintenance = signal<MaintenanceEntry[]>([]);
  readonly maintenanceError = signal('');
  readonly maintenanceLoading = signal(false);
  readonly journal = signal<{ unit: string; loading: boolean; data?: HostSection; error?: string } | null>(null);
  readonly journalFilter = signal({ unit: '', minutes: 60, priority: null as number | null, text: '' });
  readonly capacity = signal<Trends>({});
  readonly trackedMounts = computed(() => Object.keys(this.capacity()));
  readonly capacityError = signal('');
  private capacityRevision = 0;
  private capacityKey = '';
  private capacitySnapshot?: HostOverview;
  async observeCapacity(snapshot: HostOverview) {
    const host = snapshot.target ?? this.host();
    if (!host || host.id !== this.host()?.id) return;
    const revision = ++this.capacityRevision;
    this.capacityKey = '';
    this.capacitySnapshot = snapshot;
    try {
      const key = 'admin-tower.capacity.v1.' + await observationKey(host);
      if (this.destroyRef.destroyed || revision !== this.capacityRevision) return;
      const previous = savedCapacity(key);
      this.capacityKey = key;
      this.storeCapacity(updateCapacity(previous, snapshot));
    } catch { this.capacityError.set('Capacity history is unavailable.'); }
  }
  toggleCapacity(mount: string) {
    if (!this.capacityKey || !this.capacitySnapshot || !mount.startsWith('/')) {
      this.capacityError.set('Wait for a complete storage snapshot before tracking this mount.');
      return;
    }
    if (!this.capacity()[mount] && this.trackedMounts().length >= 16) {
      this.capacityError.set('Track up to 16 mounts at a time.');
      return;
    }
    this.storeCapacity(updateCapacity(this.capacity(), this.capacitySnapshot, mount));
  }
  private storeCapacity(trends: Trends) {
    this.capacity.set(trends);
    try {
      if (Object.keys(trends).length) localStorage.setItem(this.capacityKey, JSON.stringify(trends));
      else localStorage.removeItem(this.capacityKey);
      this.capacityError.set('');
    } catch { this.capacityError.set('Could not persist capacity history locally.'); }
  }
  readonly diskUsage = signal<{ mount: string; requestId?: string; result?: DiskUsage; error?: string } | null>(null);
  readonly maintenanceActions = MAINTENANCE_ACTIONS;
  readonly timelineOpen = signal(false);
  readonly maintenanceRun = signal<string | null>(null);
  readonly displayedMaintenance = computed(() => {
    const run = this.maintenanceRun();
    return run ? this.maintenance().filter(entry => entry.id === run) : this.maintenance();
  });
  readonly maintenanceRoutes = { packages: '/automation/packages', reboot: '/automation/reboot',
    'release-upgrade': '/automation/upgrade-readiness', ping: '/automation/ping', hostname: null };
  readonly maintenanceStates: Record<string, string> = {
    waiting: 'Waiting', ready: 'Reviewed', launching: 'Starting', running: 'Running',
    upgrading: 'Upgrading', rebooting: 'Rebooting', unknown: 'Outcome unconfirmed',
    successful: 'Successful', succeeded: 'Verified', restored: 'Recovery verified', failed: 'Needs attention', skipped: 'Skipped',
    unreachable: 'Unreachable', 'timed-out': 'Timed out', cancelled: 'Cancelled',
  };
  readonly overview = signal<HostOverview | null>(null);
  readonly terminals = signal<Terminal[]>([]);
  readonly review = signal<ActionReview | null>(null);
  readonly ansibleReview = signal(false);
  readonly operation = signal<HostOperation | null>(null);
  readonly busy = signal(false);
  readonly error = signal('');
  readonly tab = signal('system');
  readonly accountActions = signal(false);
  readonly serviceActions = signal(false);
  readonly kernels = signal<import('../hosts/hosts.service').KernelInventory | null>(null);
  readonly kernelBusy = signal(false);
  readonly kernelError = signal('');
  async loadKernels() {
    const host = this.host();
    if (!host || this.kernelBusy()) return;
    this.kernelBusy.set(true); this.kernelError.set('');
    try {
      const observed = await this.service.system(host);
      if (this.host()?.id === host.id) this.kernels.set(observed.kernelInventory ?? null);
    } catch (error) {
      if (this.host()?.id === host.id) this.kernelError.set(this.message(error));
    } finally { this.kernelBusy.set(false); }
  }
  readonly evidenceTab: Record<EvidenceKind, string> = {
    sudo: 'accounts', service: 'services', failure: 'services', storage: 'storage',
    'disk-health': 'storage', workloads: 'processes', 'kernel-preview': 'system',
    certificate: 'system', clock: 'system', repositories: 'system',
  };
  readonly handover = signal<Record<string, { label: string; at: string; value: string }>>({});
  readonly selectedFindings = signal<string[]>([]);
  readonly findingKeys = computed(() => Object.keys(this.handover()));
  readonly handoverPreview = computed(() => this.selectedFindings().flatMap(key => {
    const row = this.handover()[key];
    return row ? [row] : [];
  }));
  toggleFinding(key: string) {
    this.selectedFindings.update(current => current.includes(key)
      ? current.filter(entry => entry !== key) : [...current, key]);
  }
  downloadHandover() {
    const findings = this.handoverPreview();
    if (findings.length) downloadJson('host-health.json', { schemaVersion: 1, exportedAt: new Date().toISOString(), findings });
  }
  private rememberFindings(kind: EvidenceKind, rows: HostEvidence[]) {
    if (!['clock', 'disk-health', 'workloads', 'certificate', 'repositories'].includes(kind)) return;
    const at = new Date().toISOString();
    this.selectedFindings.update(selected => selected.filter(key => !key.startsWith(kind + '.')));
    this.handover.update(previous => {
      const next = Object.fromEntries(Object.entries(previous).filter(([key]) => !key.startsWith(kind + '.')));
      rows.forEach((row, i) => {
        next[kind + '.' + i] = { label: reportText(row.label), at,
          value: (row.available ? '' : 'Unavailable · ') + row.text.split('\n').map(reportText).join('\n') };
      });
      return next;
    });
  }
  private resetHandover() {
    this.handover.set({});
    this.selectedFindings.set([]);
  }
  readonly certificateTarget = computed(() => {
    const check = this.host()?.settings.maintenanceCheck;
    return check?.kind === 'http' && check.target.startsWith('https://') ? check.target : '';
  });
  readonly evidence = signal<{ hostId: string; unit?: string; kind: EvidenceKind; loading: boolean; rows?: HostEvidence[]; error?: string } | null>(null);
  async loadEvidence(kind: EvidenceKind, unit?: string) {
    const host = this.host();
    if (!host) return;
    const pending = { hostId: host.id, kind, unit, loading: true };
    this.rememberFindings(kind, []);
    this.evidence.set(pending);
    try {
      const started = Date.now();
      const elapsedStart = performance.now();
      const rows = await this.service.evidence(host.id, kind, unit);
      if (kind === 'clock') {
        const elapsed = Math.ceil(performance.now() - elapsedStart);
        rows.push(clockEstimate(rows[0]?.remoteMillis, started, Date.now(), elapsed));
      }
      if (this.host()?.id === host.id && this.evidence() === pending) {
        this.rememberFindings(kind, rows);
        this.evidence.set({ ...pending, loading: false, rows });
      }
    } catch (error) {
      if (this.host()?.id === host.id && this.evidence() === pending) this.evidence.set({ ...pending, loading: false, error: String(error) });
    }
  }
  private readonly document = inject(DOCUMENT);
  private readonly injector = inject(Injector);
  terminal = '';
  username = '';
  group = '';
  member = '';
  membershipGroup = '';
  membershipAdd = true;
  unit = '';
  verb: 'start' | 'stop' | 'restart' | 'reload' | 'enable' | 'disable' = 'restart';
  private generation = 0;
  private timer?: ReturnType<typeof setTimeout>;
  readonly tabs = [
    { id: 'system', label: 'Overview', sections: ['system', 'cpu'] },
    { id: 'network', label: 'Networking', sections: ['interfaces', 'routes', 'routes6', 'ports'] },
    { id: 'storage', label: 'Storage', sections: ['storage', 'disks'] },
    { id: 'processes', label: 'Processes', sections: ['processes'] },
    { id: 'accounts', label: 'Users & groups', sections: ['users', 'groups'] },
    { id: 'services', label: 'Services', sections: ['services', 'serviceFiles', 'failedServices'] },
    { id: 'logs', label: 'Logs', sections: ['logs'] },
    { id: 'firewall', label: 'Firewall', sections: ['nftables', 'iptables', 'ip6tables', 'ufw', 'firewalld'] },
  ];
  readonly labels: Record<string, string> = {
    system: 'Operating system & resources', cpu: 'CPU', interfaces: 'Addresses & interfaces', routes: 'IPv4 routes', routes6: 'IPv6 routes', ports: 'Listening sockets',
    storage: 'Filesystem capacity', disks: 'Block devices', processes: 'Processes', users: 'Users', groups: 'Groups',
    services: 'Loaded services', serviceFiles: 'Service startup', failedServices: 'Failed services', logs: 'Journal',
    nftables: 'nftables ruleset', iptables: 'IPv4 iptables rules', ip6tables: 'IPv6 iptables rules', ufw: 'UFW status', firewalld: 'firewalld zones',
  };
  readonly facts = computed(() => {
    const output = this.overview()?.sections.find(s => s.id === 'system' && s.status === 'ok')?.output ?? '';
    const value = (prefix: string) => output.split('\n').find(l => l.startsWith(prefix))?.slice(prefix.length).trim().replace(/^"|"$/g, '') ?? 'Unavailable';
    const total = Number.parseInt(value('MemTotal:'));
    const available = Number.parseInt(value('MemAvailable:'));
    return [
      { label: 'Operating system', value: value('PRETTY_NAME=') },
      { label: 'Hostname', value: value('Hostname:') },
      { label: 'Kernel', value: value('Kernel:') },
      ...(value('SELinux:') === 'Unavailable' ? [] : [{ label: 'SELinux', value: value('SELinux:') }]),
      { label: 'Uptime', value: value('Uptime:') },
      { label: 'Logical CPUs', value: value('Logical CPUs:') },
      { label: 'Load · 1 / 5 / 15 min', value: value('Load:').split(/\s+/).slice(0, 3).join(' / ') },
      { label: 'Memory used / total', value: Number.isFinite(total) && Number.isFinite(available) && total > 0 ? `${((total - available) / 1048576).toFixed(1)} / ${(total / 1048576).toFixed(1)} GiB` : 'Unavailable' },
    ];
  });
  readonly sections = computed(() => this.overview()?.sections.filter(s => this.tabs.find(t => t.id === this.tab())?.sections.includes(s.id)) ?? []);
  readonly locked = computed(() => this.busy() || this.operation()?.state === 'running');
  readonly canChange = computed(() => (this.overview()?.capabilities?.accounts ?? !!this.overview()?.supported) && !this.locked());
  readonly canChangeServices = computed(() => (this.overview()?.capabilities?.services ?? !!this.overview()?.supported) && !this.locked());
  readonly users = computed(() => this.names('users'));
  readonly groups = computed(() => this.names('groups'));
  readonly units = computed(() => [...new Set((this.overview()?.sections.filter(s => ['services', 'serviceFiles', 'failedServices'].includes(s.id) && s.status === 'ok') ?? []).flatMap(s => s.output.split('\n').map(l => l.trim().replace(/^[●×]\s*/, '').split(/\s+/)[0]).filter(u => u.endsWith('.service'))))].sort());

  constructor() {
    this.destroyRef.onDestroy(() => { ++this.generation; clearTimeout(this.timer); clearTimeout(this.refreshTimer); this.cancelDiskUsage(); });
    effect(() => { const tab = this.tab(); this.visited.update(tabs => tabs.has(tab) ? tabs : new Set([...tabs, tab])); });
    this.route.queryParamMap?.pipe(takeUntilDestroyed()).subscribe(params => {
      this.maintenanceRun.set(params.get('run'));
      if (this.maintenanceRun()) this.timelineOpen.set(true);
      const tab = params.get('tab');
      this.tab.set(this.tabs.some(t => t.id === tab) ? tab! : 'system');
    });
    this.route.paramMap.pipe(takeUntilDestroyed()).subscribe(params => {
      const generation = ++this.generation;
      this.timelineOpen.set(!!this.maintenanceRun());
      clearTimeout(this.timer); clearTimeout(this.refreshTimer); ++this.refreshRevision; this.refreshing.set(false);
      this.visited.set(new Set([this.tab()]));
      this.host.set(null); this.overview.set(null); this.review.set(null); this.operation.set(null); this.error.set(''); this.connectionStatus.set(''); this.kernels.set(null); this.kernelError.set('');
      ++this.bookRevision; this.runbook.set(null);
      ++this.failureRevision; this.serviceChanges.set(null);
      this.resetHandover(); this.journal.set(null); this.evidence.set(null);
      this.cancelDiskUsage();
      this.diskUsage.set(null);
      ++this.capacityRevision;
      this.capacityKey = '';
      this.capacitySnapshot = undefined;
      this.capacity.set({});
      this.capacityError.set('');
      this.accountActions.set(false); this.serviceActions.set(false);
      this.username = this.group = this.member = this.membershipGroup = this.unit = '';
      if (this.service.desktop) void this.load(params.get('id') ?? '', generation);
    });
  }
  selectTab(id: string) {
    this.tab.set(id);
    void this.router.navigate([], { relativeTo: this.route, queryParams: { tab: id === 'system' ? null : id }, queryParamsHandling: 'merge' });
  }
  switchHost(id: string) {
    if (id !== this.host()?.id) void this.router.navigate(['/hosts', id], { queryParams: { tab: this.tab() } });
  }
  sectionTab(id: string) { return this.tabs.find(t => t.sections.includes(id))?.id; }
  readonly tableSections = computed(() => this.overview()?.sections.filter(s => this.visited().has(this.sectionTab(s.id) ?? '') && !['accounts', 'firewall'].includes(this.sectionTab(s.id) ?? '')) ?? []);
  readonly accountSections = computed(() => this.overview()?.sections.filter(s => ['users', 'groups'].includes(s.id)) ?? [], { equal: (a, b) => a.length === b.length && a.every((s, i) => s === b[i]) });
  readonly firewallSections = computed(() => this.overview()?.sections.filter(s => this.sectionTab(s.id) === 'firewall') ?? [], { equal: (a, b) => a.length === b.length && a.every((s, i) => s === b[i]) });
  readonly firewallListeners = computed(() => listenerEvidence(this.overview()?.sections.find(section => section.id === 'ports'), this.firewallSections()));
  @HostListener('document:keydown', ['$event'])
  shortcut(event: KeyboardEvent) {
    if (event.defaultPrevented || this.review() || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest('input, textarea, select, [contenteditable="true"], .xterm')) return;
    if (event.altKey && /^[1-8]$/.test(event.key)) {
      event.preventDefault(); this.selectTab(this.tabs[Number(event.key) - 1].id);
    } else if (!event.altKey && event.key === '/') {
      const search = [...this.document.querySelectorAll<HTMLInputElement>('tower-host-detail input[type="search"]')].find(el => el.getClientRects().length);
      if (search) { event.preventDefault(); search.focus(); }
    }
  }
  async openConsole() {
    const host = this.host();
    const expected = host?.settings.consoleUrl;
    if (!host || !expected || this.locked()) return;
    this.connectionStatus.set('');
    await this.perform(async generation => {
      await invoke('open_recovery_console', { id: host.id, expected });
      if (generation === this.generation) this.connectionStatus.set('Recovery console sent to the system browser.');
    });
  }
  async connect() {
    const host = this.host(); if (!host || !this.terminal || this.locked()) return;
    await this.perform(async generation => {
      await this.service.connect(host.id, this.terminal);
      if (generation === this.generation) this.connectionStatus.set('Terminal opened. Complete SSH authentication there.');
    });
  }
  downloadEvidence(entry: MaintenanceEntry) {
    if (this.maintenanceRun() !== entry.id) return;
    const evidence = recoveryEvidence(entry);
    if (evidence) downloadJson(`recovery-${evidence.runId}.json`, evidence);
    else this.maintenanceError.set('Cannot export evidence without a valid run ID.');
  }
  async loadMaintenance(hostId: string) {
    this.maintenanceLoading.set(true);
    this.maintenance.set([]);
    this.maintenanceError.set('');
    try {
      const entries = await invoke<MaintenanceEntry[]>('maintenance_history', { hostId });
      if (this.host()?.id === hostId) this.maintenance.set(entries);
    } catch (error) {
      if (this.host()?.id === hostId) this.maintenanceError.set(String(error));
    } finally {
      if (this.host()?.id === hostId) this.maintenanceLoading.set(false);
    }
  }
  async loadServiceJournal(unit: string, useFilters = false) {
    const host = this.host();
    if (!host) return;
    const request = { unit, loading: true };
    this.journal.set(request);
    try {
      const filters = useFilters ? this.journalFilter() : { minutes: 1440, priority: null, text: '' };
      const data = await invoke<HostSection>('service_journal', { id: host.id, filter: { ...filters, unit: unit.trim() || null } });
      if (this.journal() === request) this.journal.set({ unit, loading: false, data });
    } catch (error) {
      if (this.journal() === request) this.journal.set({ unit, loading: false, error: String(error) });
    }
  }
  updateJournalFilter(change: Partial<{ unit: string; minutes: number; priority: number | null; text: string }>) {
    this.journalFilter.update(filter => ({ ...filter, ...change }));
  }
  async loadDiskUsage(mount: string) {
    const host = this.host();
    if (!host || this.diskUsage()?.requestId) return;
    const requestId = crypto.randomUUID();
    this.diskUsage.set({ mount, requestId });
    try {
      const result = await invoke<DiskUsage>('disk_usage', { id: host.id, mount, requestId });
      if (this.diskUsage()?.requestId === requestId) this.diskUsage.set({ mount, result });
    } catch (error) {
      if (this.diskUsage()?.requestId === requestId) this.diskUsage.set({ mount, error: String(error) });
    }
  }
  cancelDiskUsage() {
    const query = this.diskUsage();
    if (!query?.requestId) return;
    this.diskUsage.set({ mount: query.mount, error: 'Disk usage query cancelled.' });
    void invoke('cancel_disk_usage', { requestId: query.requestId }).catch(() => undefined);
  }
  cancelReview() {
    (this.document.getElementById('action-review') as HTMLDialogElement | null)?.close();
    this.review.set(null); this.returnFocus?.focus({ preventScroll: true });
  }
  rowAction(id: string) {
    return id === 'users' ? 'Manage groups' : id === 'groups' ? 'Manage members' : ['services', 'serviceFiles', 'failedServices'].includes(id) ? 'Manage' : '';
  }
  openAccount(field: 'username' | 'group') {
    this.accountActions.set(true);
    afterNextRender(() => this.document.querySelector<HTMLInputElement>(`#account-editor input[name="${field}"]`)?.focus(), { injector: this.injector });
  }
  selectRow(id: string, row: string[]) {
    if (!this.canChange()) return;
    if (id === 'users' || id === 'groups') {
      if (id === 'users') this.member = row[0]; else this.membershipGroup = row[0];
      this.accountActions.set(true);
    } else { this.unit = row[0]; this.serviceActions.set(true); }
    const editor = this.document.getElementById(id === 'users' || id === 'groups' ? 'account-editor' : 'service-editor');
    editor?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    editor?.querySelector('summary')?.focus();
  }
  private names(id: string) {
    return (this.overview()?.sections.find(s => s.id === id && s.status === 'ok')?.output ?? '').split('\n').map(l => l.split(':')[0]).filter(Boolean);
  }
  private async load(id: string, generation: number) {
    this.busy.set(true);
    try {
      const [hosts, terminals] = await Promise.all([this.service.list(), this.service.terminals()]);
      if (generation !== this.generation) return;
      const host = hosts.find(h => h.id === id);
      if (!host) throw new Error('This host is no longer in the inventory.');
      this.hosts.set(hosts); this.host.set(host); this.terminals.set(terminals); this.terminal = terminals[0]?.id ?? '';
      const snapshot = await this.service.inspect(id);
      if (generation === this.generation) this.applySnapshot(snapshot);
    } catch (error) { if (generation === this.generation) this.error.set(this.message(error)); }
    finally { if (generation === this.generation) { this.busy.set(false); this.scheduleRefresh(); } }
  }
  setRefreshInterval(seconds: number) {
    this.refreshInterval.set([0, 15, 30, 60].includes(Number(seconds)) ? Number(seconds) : 15);
    this.scheduleRefresh();
  }
  private scheduleRefresh() {
    clearTimeout(this.refreshTimer);
    if (!this.refreshInterval()) return;
    this.refreshTimer = setTimeout(async () => {
      if (this.document.visibilityState === 'visible' && !this.locked() && !this.review() && !this.overview()?.elevated) await this.refresh();
      else this.scheduleRefresh();
    }, this.refreshInterval() * 1000);
  }
  async refresh() {
    const host = this.host();
    if (!host || this.locked() || this.refreshing() || this.review()) { this.scheduleRefresh(); return; }
    const generation = this.generation, revision = ++this.refreshRevision;
    this.refreshing.set(true); this.error.set('');
    try {
      const snapshot = await this.service.inspect(host.id);
      if (generation === this.generation && revision === this.refreshRevision) this.applySnapshot(snapshot);
    } catch (error) {
      if (generation === this.generation && revision === this.refreshRevision) this.error.set(this.message(error));
    } finally {
      if (generation === this.generation) { this.refreshing.set(false); this.scheduleRefresh(); }
    }
  }
  async prepare(action: HostAction) {
    const host = this.host();
    if (!host || this.locked() || (action.kind === 'service' ? !this.canChangeServices() : action.kind !== 'inspect' && !this.canChange())) return;
    ++this.refreshRevision;
    this.returnFocus = this.document.activeElement as HTMLElement | null;
    this.review.set(null);
    await this.perform(async generation => {
      const review = await this.service.review(host.id, action);
      if (generation === this.generation) {
        this.ansibleReview.set(action.kind !== 'service' && action.kind !== 'inspect');
        this.review.set(review);
        afterNextRender(() => {
          if (this.review()?.id !== review.id) return;
          (this.document.getElementById('action-review') as HTMLDialogElement | null)?.showModal();
          const heading = this.document.getElementById('review-heading');
          heading?.focus({ preventScroll: true });
        }, { injector: this.injector });
      }
    });
  }
  async execute() {
    const review = this.review();
    if (!review || (!this.terminal && !this.ansibleReview()) || this.locked()) return;
    await this.perform(async generation => {
      this.cancelReview();
      const job = await this.service.start(review.id, this.terminal);
      if (generation !== this.generation) return;
      this.accept(job);
      if (job.state === 'running') this.schedule(job, generation);
    });
  }
  private schedule(job: HostOperation, generation: number) {
    this.timer = setTimeout(async () => {
      try {
        const next = await this.service.operation(job.hostId, job.id);
        if (generation !== this.generation) return;
        this.accept(next);
        if (next.state === 'running') this.schedule(next, generation);
      } catch (error) {
        if (generation !== this.generation) return;
        this.error.set(this.message(error));
        this.operation.set({ ...job, state: 'unknown', message: 'Could not read the result. Refresh the host before another action; the change may have applied.' });
      }
    }, 1000);
  }
  private accept(job: HostOperation) {
    this.operation.set(job);
    if (job.overview) {
      const updated = new Set(job.overview.sections.map(section => section.id));
      const sections = [...(this.overview()?.sections ?? []).filter(section => !updated.has(section.id)), ...job.overview.sections];
      const previous = this.overview();
      const partial = previous?.sections.some(section => !updated.has(section.id));
      if (updated.has('storage')) void this.observeCapacity(job.overview);
      if (updated.has('failedServices')) void this.compareServices(job.overview);
      this.applySnapshot({ ...job.overview, sections,
        ...(partial ? { collectedAt: previous!.collectedAt, elevated: previous!.elevated } : {}),
      }, false);
    }
  }
  private applySnapshot(snapshot: HostOverview, compare = true) {
    if (compare) {
      void this.compareServices(snapshot);
      void this.observeCapacity(snapshot);
    }
    const saved = this.overview();
    const previousHost = this.host();
    const sameConnection = !snapshot.target || (previousHost && connectionKey(previousHost) === connectionKey(snapshot.target));
    if (!compare && !snapshot.capabilities && saved?.capabilities && sameConnection) {
      snapshot = { ...snapshot, capabilities: saved.capabilities };
    }
    const previous = new Map(this.overview()?.sections.map(section => [section.id, section]));
    snapshot = { ...snapshot, sections: snapshot.sections.map(section => {
      const old = previous.get(section.id);
      return old && old.output === section.output && old.status === section.status && old.truncated === section.truncated ? old : section;
    }) };
    if (snapshot.target && previousHost && snapshot.target.id === previousHost.id) {
      if (connectionKey(previousHost) !== connectionKey(snapshot.target)) {
        this.resetHandover(); this.evidence.set(null);
        ++this.bookRevision;
        this.runbook.set(null);
      }
      this.host.set(snapshot.target);
    }
    this.overview.set(snapshot);
    const at = new Date(snapshot.collectedAt * 1000).toISOString();
    const findings: Record<string, { label: string; at: string; value: string }> = {};
    for (const fact of this.facts()) {
      if (['Operating system', 'Kernel', 'Uptime', 'Load · 1 / 5 / 15 min', 'Memory used / total'].includes(fact.label)) {
        findings['system.' + fact.label] = { label: fact.label, at, value: reportText(fact.value) };
      }
    }
    const units = failedUnits(snapshot);
    if (units) findings['system.failed'] = { label: 'Failed services', at, value: String(units.units.length) };
    for (const key of this.selectedFindings()) {
      if (key.startsWith('system.') && this.handover()[key]) findings[key] = this.handover()[key];
    }
    this.handover.update(previous => ({ ...Object.fromEntries(Object.entries(previous)
      .filter(([key]) => !key.startsWith('system.'))), ...findings }));


  }
  private async perform(work: (generation: number) => Promise<void>) {
    const generation = this.generation;
    this.busy.set(true); this.error.set('');
    try { await work(generation); }
    catch (error) { if (generation === this.generation) this.error.set(this.message(error)); }
    finally { if (generation === this.generation) this.busy.set(false); }
  }
  private message(error: unknown) { return error instanceof Error ? error.message : typeof error === 'string' ? error : 'The host operation did not complete.'; }
}
