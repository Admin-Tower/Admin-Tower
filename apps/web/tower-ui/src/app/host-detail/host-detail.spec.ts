import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { BehaviorSubject } from 'rxjs';
import { clockEstimate, HostDetail } from './host-detail';
import { Host, HostOverview, HostsService } from '../hosts/hosts.service';
import { AutomationRunner } from '../automation/automation-runner.service';
import { QuickReboot } from '../automation/reboot/quick-reboot.service';

const host: Host = { id: 'one', settings: { name: 'Debian', address: 'example.com', username: 'admin', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } };
const overview: HostOverview = { collectedAt: 123, elevated: false, supported: true, sections: [
  { id: 'system', status: 'ok', output: 'ID=debian', truncated: false },
  { id: 'users', status: 'ok', output: 'admin:1000:1000::/home/admin:/bin/bash', truncated: false },
  { id: 'groups', status: 'ok', output: 'ops:1001:admin', truncated: false },
  { id: 'serviceFiles', status: 'ok', output: 'ssh.service enabled enabled', truncated: false },
  { id: 'nftables', status: 'denied', output: 'Operation not permitted', truncated: false },
] };

describe('HostDetail', () => {
  const params = new BehaviorSubject(convertToParamMap({ id: 'one' }));
  let service: { desktop: boolean; list: ReturnType<typeof vi.fn>; terminals: ReturnType<typeof vi.fn>; inspect: ReturnType<typeof vi.fn>; review: ReturnType<typeof vi.fn>; start: ReturnType<typeof vi.fn>; operation: ReturnType<typeof vi.fn> };
  beforeEach(async () => {
    params.next(convertToParamMap({ id: 'one' }));
    service = { desktop: true, list: vi.fn().mockResolvedValue([host]), terminals: vi.fn().mockResolvedValue([{ id: 'xterm', label: 'xterm' }]), inspect: vi.fn().mockResolvedValue(overview), review: vi.fn().mockResolvedValue({ id: 'review', host, summary: 'Create user alice', command: 'useradd alice', warning: 'Locked password', expiresAt: 9999999999 }), start: vi.fn().mockResolvedValue({ id: 'review', hostId: 'one', state: 'unknown', message: 'Connection lost', overview: null }), operation: vi.fn() };
    await TestBed.configureTestingModule({ imports: [HostDetail], providers: [provideRouter([]), { provide: ActivatedRoute, useValue: { paramMap: params } }, { provide: HostsService, useValue: service }] }).compileComponents();
  });
  afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });
  it('hands the displayed console link to the desktop without navigating the webview', async () => {
    const expected = 'https://console.example.net/servers/one';
    service.list.mockResolvedValue([{ ...host, settings: { ...host.settings, consoleUrl: expected } }]);
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const invoke = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    expect(fixture.nativeElement.querySelector('a[href^="https://console.example.net"]')).toBeNull();
    await fixture.componentInstance.openConsole();
    expect(invoke).toHaveBeenCalledWith('open_recovery_console', { id: host.id, expected }, undefined);
    expect(fixture.componentInstance.connectionStatus()).toContain('system browser');
  });

  it('shows failure status and filtered journal evidence for the selected service', async () => {
    const evidence = vi.fn().mockResolvedValue([
      { label: 'Failure status', text: 'Restarts: 0', available: true },
      { label: 'Warnings and errors', text: 'Journal access limited', available: false },
    ]);
    Object.assign(service, { evidence });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    component.selectTab('services');
    await component.loadEvidence('failure', 'example.service');
    fixture.detectChanges();
    expect(evidence).toHaveBeenCalledWith('one', 'failure', 'example.service');
    expect(fixture.nativeElement.textContent).toContain('Restarts: 0');
    expect(fixture.nativeElement.textContent).toContain('Journal access limited');
  });

  it('keeps recovery notes local and sends only a reviewed unit action', async () => {
    const notes = new Map<string, string>();
    vi.stubGlobal('localStorage', { getItem: (key: string) => notes.get(key),
      setItem: (key: string, value: string) => notes.set(key, value), removeItem: (key: string) => notes.delete(key) });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    component.selectTab('services');
    await component.openRunbook('ssh.service');
    component.saveRunbook('Check the recovery console first');
    component.runbook.set(null);
    await component.openRunbook('ssh.service');
    expect(component.runbook()?.text).toBe('Check the recovery console first');
    expect([...notes.keys()].join('')).not.toContain('id_ed25519');
    fixture.detectChanges();
    const button = Array.from(fixture.nativeElement.querySelectorAll('button') as NodeListOf<HTMLButtonElement>)
      .find(item => item.textContent?.trim() === 'Review restart');
    button?.click();
    await fixture.whenStable();
    expect(service.review).toHaveBeenCalledWith(host.id, { kind: 'service', unit: 'ssh.service', verb: 'restart' });
    expect(service.start).not.toHaveBeenCalled();
    component.saveRunbook('');
    expect(notes.size).toBe(0);
  });

  it('previews only selected findings and drops replaced observations', async () => {
    const evidence = vi.fn().mockResolvedValue([{ label: 'Clock', available: true, text: 'token=private' }]);
    Object.assign(service, { evidence });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    expect(component.handoverPreview()).toEqual([]);
    await component.loadEvidence('clock');
    component.toggleFinding('clock.0');
    expect(component.handoverPreview()).toEqual([{ label: 'Clock', value: '[redacted]', at: expect.stringContaining('T') }]);
    expect(JSON.stringify(component.handoverPreview())).not.toContain('example.com');
    await component.loadEvidence('clock');
    expect(component.handoverPreview()).toEqual([]);
  });

  it('distinguishes an empty unit journal from unavailable diagnostics', async () => {
    const invoke = vi.fn().mockResolvedValueOnce({ id: 'serviceJournal', status: 'ok', output: '', truncated: false })
      .mockRejectedValueOnce('Journal unavailable');
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    await component.loadServiceJournal('example.service');
    expect(component.journal()).toMatchObject({ unit: 'example.service', loading: false, data: { output: '' } });
    await component.loadServiceJournal('other.service');
    expect(component.journal()).toEqual({ unit: 'other.service', loading: false, error: 'Journal unavailable' });
    expect(invoke).toHaveBeenLastCalledWith('service_journal', {
      id: 'one', filter: { unit: 'other.service', minutes: 1440, priority: null, text: '' },
    }, undefined);
    component.updateJournalFilter({ unit: 'search.service', minutes: 15, priority: 3, text: 'connection refused' });
    await component.loadServiceJournal('search.service', true);
    expect(invoke).toHaveBeenLastCalledWith('service_journal', {
      id: 'one', filter: { unit: 'search.service', minutes: 15, priority: 3, text: 'connection refused' },
    }, undefined);
  });

  it('cancels the disk query and ignores a late result', async () => {
    let finish!: (value: unknown) => void;
    const invoke = vi.fn().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
      .mockResolvedValueOnce(undefined);
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    const pending = component.loadDiskUsage('/');
    const requestId = component.diskUsage()?.requestId;
    expect(requestId).toBeTruthy();
    component.cancelDiskUsage();
    expect(invoke).toHaveBeenLastCalledWith('cancel_disk_usage', { requestId }, undefined);
    finish({ entries: [{ name: 'var', bytes: 42 }], partial: false, skipped: 0 });
    await pending;
    expect(component.diskUsage()).toEqual({ mount: '/', error: 'Disk usage query cancelled.' });
  });
  it('displays the shared quick action results without changing routes', async () => {
    const runner = TestBed.inject(AutomationRunner);
    const reboot = TestBed.inject(QuickReboot);
    runner.selection.rememberPing({ id: 'ping', active: false, elapsedMs: 1, targetLabel: 'Debian', message: '',
      results: [{ host, outcome: 'successful', diagnostics: '' }] }, true);
    reboot.rebootHost.set(host);
    reboot.rebootPending.set(true);
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toContain('Ping · Passed');
    expect(fixture.nativeElement.textContent).toContain('Rebooting');
    reboot.rebootPending.set(false);
    reboot.rowReboot.set({ id: 'reboot', phase: 'finished', active: false, stopRequested: false, targetLabel: 'Debian',
      results: [{ host, state: 'successful', rebootRequired: false, plan: null, logs: '', message: '' }] });
    await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toContain('Reboot verified');
    expect(fixture.componentInstance.host()?.id).toBe(host.id);
  });
  it('selecting a host inspects without launching or requesting privileges', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    expect(service.inspect).toHaveBeenCalledWith('one');
    expect(service.review).not.toHaveBeenCalled(); expect(service.start).not.toHaveBeenCalled();
    expect(fixture.componentInstance.users()).toEqual(['admin']);
    expect(fixture.componentInstance.units()).toEqual(['ssh.service']);
    fixture.componentInstance.tab.set('firewall'); await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toContain('Permission required');
    expect(fixture.nativeElement.textContent).toContain('Read-only');
  });
  it('requires a review and consumes it once even when outcome is unknown', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable(); const component = fixture.componentInstance;
    await component.execute(); expect(service.start).not.toHaveBeenCalled();
    await component.prepare({ kind: 'createUser', username: 'alice' });
    expect(service.start).not.toHaveBeenCalled();
    await component.execute(); await component.execute();
    expect(service.start).toHaveBeenCalledExactlyOnceWith('review', 'xterm');
    expect(component.operation()?.state).toBe('unknown');
    expect(component.overview()).toEqual(overview);
    expect(service.operation).not.toHaveBeenCalled();
  });
  it('retains the previous snapshot on refresh failure', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    service.inspect.mockRejectedValue('SSH failed'); await fixture.componentInstance.refresh();
    expect(fixture.componentInstance.overview()).toEqual(overview);
    expect(fixture.componentInstance.error()).toBe('SSH failed');
  });
  it('labels refreshed data with the native snapshot target', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    const component = fixture.componentInstance;
    component.toggleFinding('system.Kernel');
    const before = component.handoverPreview();
    expect(before).toHaveLength(1);
    service.inspect.mockResolvedValue({ ...overview, collectedAt: 456 });
    await component.refresh();
    expect(component.handoverPreview()).toEqual(before);
    const target = { ...host, settings: { ...host.settings, address: 'changed.example.com' } };
    service.inspect.mockResolvedValue({ ...overview, target });
    await fixture.componentInstance.refresh();
    expect(fixture.componentInstance.host()?.settings.address).toBe('changed.example.com');
    expect(component.handoverPreview()).toEqual([]);
    expect(component.findingKeys()).toContain('system.Kernel');
  });
  it('shows versioned capabilities and disables unverified maintenance', async () => {
    service.inspect.mockResolvedValue({ ...overview, supported: false, capabilities: {
      distro: 'fedora', version: '45', inspect: true, accounts: false, services: false,
      packageUpdates: false, reboot: false, releaseUpgrade: false,
    } });
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const page: HTMLElement = fixture.nativeElement;
    expect(page.textContent).toContain('fedora 45');
    expect(page.textContent).toContain('Inspection only');
    expect(page.textContent).not.toContain('Upgrade readiness');
    expect(Array.from(page.querySelectorAll('button')).find(b => b.textContent.trim() === 'Reboot now')?.disabled).toBe(true);
  });

  it('shows observed SELinux mode without inferring disabled from missing evidence', async () => {
    const fixture = TestBed.createComponent(HostDetail);
    await fixture.whenStable();
    const component = fixture.componentInstance;
    expect(component.facts().some(f => f.label === 'SELinux')).toBe(false);
    service.inspect.mockResolvedValue({ ...overview, supported: false, sections: [
      { id: 'system', status: 'ok', output: 'ID=rhel\nVERSION_ID=9.6\nSELinux: Enforcing', truncated: false },
    ] });
    await component.refresh();
    expect(component.facts()).toContainEqual({ label: 'SELinux', value: 'Enforcing' });
  });

  it('disables changes on unsupported hosts', async () => {
    service.inspect.mockResolvedValue({ ...overview, supported: false });
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    await fixture.componentInstance.prepare({ kind: 'createGroup', group: 'ops' });
    expect(service.review).not.toHaveBeenCalled();
  });
  it('ignores a stale snapshot after selecting another host', async () => {
    let finish!: (value: HostOverview) => void;
    service.inspect.mockImplementationOnce(() => new Promise<HostOverview>(resolve => { finish = resolve; }));
    const fixture = TestBed.createComponent(HostDetail);
    await Promise.resolve(); await Promise.resolve();
    params.next(convertToParamMap({ id: 'missing' }));
    finish(overview); await fixture.whenStable();
    expect(fixture.componentInstance.overview()).toBeNull();
    expect(fixture.componentInstance.host()).toBeNull();
  });
  it('does not call native IPC in a browser', async () => {
    service.desktop = false;
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    expect(service.list).not.toHaveBeenCalled();
  });
  it('refreshes in the background without overlap and retains unchanged section references', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    const component = fixture.componentInstance;
    component.setRefreshInterval(0);
    const previous = component.overview()!.sections[0];
    let finish!: (value: HostOverview) => void;
    service.inspect.mockImplementationOnce(() => new Promise<HostOverview>(resolve => { finish = resolve; }));
    const pending = component.refresh();
    await component.refresh();
    expect(service.inspect).toHaveBeenCalledTimes(2);
    expect(component.refreshing()).toBe(true);
    expect(component.locked()).toBe(false);
    expect(component.overview()!.sections[0]).toBe(previous);
    finish({ ...overview, sections: overview.sections.map(section => ({ ...section })) });
    await pending;
    expect(component.overview()!.sections[0]).toBe(previous);
    expect(component.refreshing()).toBe(false);
  });
  it('pauses automatic inspection while hidden or showing a privileged snapshot', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    const component = fixture.componentInstance; component.setRefreshInterval(0);
    vi.useFakeTimers();
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    component.setRefreshInterval(15);
    await vi.advanceTimersByTimeAsync(15000);
    expect(service.inspect).toHaveBeenCalledTimes(1);
    visibility.mockReturnValue('visible');
    await vi.advanceTimersByTimeAsync(15000);
    expect(service.inspect).toHaveBeenCalledTimes(2);
    component.overview.set({ ...overview, elevated: true });
    await vi.advanceTimersByTimeAsync(30000);
    expect(service.inspect).toHaveBeenCalledTimes(2);
    component.setRefreshInterval(0); visibility.mockRestore();
  });
  it('discards background inspection results that arrive after an action review', async () => {
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    const component = fixture.componentInstance; component.setRefreshInterval(0);
    let finish!: (value: HostOverview) => void;
    service.inspect.mockImplementationOnce(() => new Promise<HostOverview>(resolve => { finish = resolve; }));
    const pending = component.refresh();
    await component.prepare({ kind: 'createUser', username: 'alice' });
    finish({ ...overview, collectedAt: 999 }); await pending;
    expect(component.overview()?.collectedAt).toBe(123);
    expect(component.review()?.id).toBe('review');
  });

  it('runs account changes without a terminal and merges verified account sections without relabeling older data', async () => {
    service.terminals.mockResolvedValue([]);
    const fixture = TestBed.createComponent(HostDetail); await fixture.whenStable();
    const component = fixture.componentInstance;
    const users = { id: 'users', status: 'ok', output: 'alice:1001:1001:Alice:/home/alice:/bin/bash', truncated: false };
    service.start.mockResolvedValue({ id: 'review', hostId: 'one', state: 'succeeded', message: 'Verified', logs: 'ansible.builtin.user', overview: { ...overview, collectedAt: 999, elevated: true, sections: [users] } });
    await component.prepare({ kind: 'createUser', username: 'alice' });
    expect(component.ansibleReview()).toBe(true);
    await component.execute();
    expect(service.start).toHaveBeenCalledExactlyOnceWith('review', '');
    expect(component.overview()?.sections.find(section => section.id === 'users')).toEqual(users);
    expect(component.overview()?.sections.find(section => section.id === 'system')).toEqual(overview.sections[0]);
    expect(component.overview()?.collectedAt).toBe(123);
    await fixture.whenStable();
    expect(fixture.nativeElement.textContent).toContain('Ansible logs');
  });

});

it('bounds clock skew by the invocation interval and rejects controller clock jumps', () => {
  expect(clockEstimate(2100, 1000, 1200, 200).text).toContain('+1000 ms (±101 ms');
  expect(clockEstimate(2100, 1000, 1200, 200).text).toContain('1970-01-01T00:00:02.100Z');
  expect(clockEstimate(2100, 1000, 9200, 200).available).toBe(false);
  expect(clockEstimate(undefined, 1000, 1200, 200).available).toBe(false);
});
