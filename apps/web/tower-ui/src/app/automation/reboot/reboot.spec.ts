import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { HostsService } from '../../hosts/hosts.service';
import { AutomationService } from '../automation.service';
import { Reboot } from './reboot';
import { RebootRun, RebootsService } from './reboots.service';

const review: RebootRun = { id: 'review-1', targetLabel: 'Ubuntu Server', phase: 'review', active: false, stopRequested: false,
  results: [{ host: { id: 'host-1', settings: { name: 'Ubuntu', address: '192.0.2.1', username: 'root', port: 22,
    authentication: { kind: 'keyFile', filename: 'key' } } }, state: 'ready', message: 'No reboot requested.', logs: 'Review complete', rebootRequired: true,
    plan: { bootId: 'old-boot', os: 'Ubuntu', createdAt: 1, requestedBy: ['libc6'], failedServices: [], sshStartup: 'ssh.socket' } }] };

describe('Reboot review', () => {
  let fixture: ComponentFixture<Reboot>;
  let component: Reboot;
  let service: Record<'latest' | 'preview' | 'apply' | 'refresh' | 'stop', ReturnType<typeof vi.fn>>;
  beforeEach(async () => {
    service = { latest: vi.fn().mockResolvedValue(null), preview: vi.fn().mockResolvedValue(review),
      apply: vi.fn().mockResolvedValue({ ...review, phase: 'apply', active: true }), refresh: vi.fn().mockResolvedValue(review), stop: vi.fn().mockResolvedValue(undefined) };
    await TestBed.configureTestingModule({ imports: [Reboot], providers: [provideRouter([]),
      { provide: RebootsService, useValue: service },
      { provide: HostsService, useValue: { desktop: true, list: vi.fn().mockResolvedValue([review.results[0].host]) } },
      { provide: AutomationService, useValue: { groups: vi.fn().mockResolvedValue([]) } },
    ] }).compileComponents();
    fixture = TestBed.createComponent(Reboot); component = fixture.componentInstance; await fixture.whenStable();
  });
  afterEach(() => fixture.destroy());
  it('reconciles uncertain hosts before previewing only confirmed failures', async () => {
    const results = ['failed', 'skipped', 'unknown', 'successful'].map(state => ({
      ...review.results[0], state, host: { ...review.results[0].host, id: state },
    }));
    const previous = { ...review, phase: 'finished', results };
    component.selection.hostIds.set(['unrelated']);
    service.latest.mockResolvedValue(previous);
    await component.poll(); fixture.detectChanges();
    await component.retryFailed();
    expect(service.preview).not.toHaveBeenCalled();
    expect(fixture.nativeElement.textContent).toContain('Unconfirmed hosts');
    service.latest.mockResolvedValue({ ...previous, results: results.filter(r => r.state !== 'unknown') });
    await component.poll();
    await component.retryFailed();
    expect(service.preview.mock.calls[0][0]).toEqual({ hostIds: ['failed'], groupIds: [] });
    expect(component.selection.hostIds()).toEqual(['unrelated']);
    expect(service.apply).not.toHaveBeenCalled();
  });

  it('shows the exclusion reason outside the eligible host list', async () => {
    service.latest.mockResolvedValue({ ...review, excluded: [{ id: 'excluded', name: 'DB', reason: 'Snapshot running' }] });
    await component.poll(); fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('DB · Snapshot running');
    expect(component.run()?.results).toHaveLength(1);
  });

  it('saves target references and requires a fresh template review without restoring approval', async () => {
    const storage = new Map<string, string>();
    vi.stubGlobal('localStorage', { getItem: (key: string) => storage.get(key), setItem: (key: string, value: string) => storage.set(key, value) });
    try {
      component.selection.groups.set([{ id: 'group', name: 'Group', memberIds: ['host-1'] }]);
      component.selection.groupIds.set(['group']);
      service.latest.mockResolvedValue(review);
      await component.preview();
      const window = { zone: 'UTC', startMinute: 60, endMinute: 180 };
      component.maintenanceWindow.set(window);
      component.minimumHealthy.set(2);
      component.saveTemplate('Weekly');
      const [item] = component.templates.entries();
      expect(item.targets).toEqual({ groupIds: ['group'], hostIds: [] });
      expect(item.action).toBe('reboot');
      expect([...storage.values()].join('')).not.toContain('192.0.2.1');
      expect([...storage.values()].join('')).not.toContain(review.id);
      component.maintenanceWindow.set(null);
      fixture.detectChanges();
      component.acknowledged.set(true); component.minimumHealthy.set(1);
      const replacement = structuredClone(review.results[0]);
      replacement.host.id = 'host-2';
      replacement.host.settings.name = 'Replacement';
      const next = { ...review, results: [replacement], id: 'fresh' };
      service.preview.mockResolvedValue(next);
      service.latest.mockResolvedValue(next);
      await component.useTemplate(item);
      await fixture.whenStable();
      expect(component.run()?.id).toBe('fresh');
      const drift = fixture.nativeElement.querySelector('[aria-label="Target changes"]').textContent;
      expect(drift).toContain('Added (1)Replacement');
      expect(drift).toContain('Missing (1)Ubuntu');
      expect(component.maintenanceWindow()).toEqual(window);
      expect(fixture.nativeElement.querySelector('tower-maintenance-window input[type=time]').value).toBe('01:00');
      expect(service.preview).toHaveBeenCalledTimes(2);
      expect(service.apply).not.toHaveBeenCalled();
      expect(component.acknowledged()).toBe(false); expect(component.minimumHealthy()).toBe(2);
    } finally { vi.unstubAllGlobals(); }
  });

  it('separates SSH recovery, unit readiness, HTTP checks and timeouts', async () => {
    const result = structuredClone(review.results[0]);
    result.host.settings.maintenanceCheck = { kind: 'service', target: 'web.service' };
    service.latest.mockResolvedValue({ ...review, phase: 'finished', results: [{ ...result, state: 'failed',
      observedBoot: { ...result.plan, bootId: 'new', sshStartup: 'ssh.service' },
      healthOutcomes: { postflight: 'timed-out' }, recoveryTimedOut: true }] });
    await component.poll(); fixture.detectChanges();
    const values = Array.from(fixture.nativeElement.querySelectorAll('[aria-label="Workload recovery"] dd'),
      (node: HTMLElement) => node.textContent);
    expect(values).toEqual(['ssh.service', 'Timed out', 'Not configured', 'Timed out during recovery']);
  });

  it('shows a second instance the review without granting control', async () => {
    service.latest.mockResolvedValue({ ...review, readOnly: true });
    await component.poll();
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Another Admin-Tower instance');
    expect(component.canApply()).toBeFalsy();
    await component.apply();
    await component.refresh();
    expect(service.apply).not.toHaveBeenCalled();
    expect(service.refresh).not.toHaveBeenCalled();
  });

  it('does not dispatch from navigation or review; confirmation is required', async () => {
    expect(service.preview).not.toHaveBeenCalled(); expect(service.apply).not.toHaveBeenCalled();
    component.selection.hostIds.set(['host-1']); service.latest.mockResolvedValue(review);
    await component.preview(); fixture.detectChanges();
    expect(service.preview).toHaveBeenCalledExactlyOnceWith({ hostIds: ['host-1'], groupIds: [] });
    expect(fixture.nativeElement.textContent).toContain('Requested by: libc6');
    expect(fixture.nativeElement.textContent).toContain('SSH verified during review: ssh.socket enabled at boot');
    expect(fixture.nativeElement.textContent).toContain('Reboot interrupts every service');
    await component.apply(); expect(service.apply).not.toHaveBeenCalled();
    const checkbox = fixture.nativeElement.querySelector('footer input') as HTMLInputElement;
    checkbox.click(); fixture.detectChanges();
    component.selection.hostIds.set(['different-host']);
    const status = fixture.nativeElement.querySelector('[aria-labelledby="reboot-results-heading"] [role=status]');
    await component.apply(status);
    expect(document.activeElement).toBe(status);
    expect(service.apply).toHaveBeenCalledExactlyOnceWith(review.id);
    expect(component.acknowledged()).toBe(false);
  });
  it('binds a linked review to one host and preserves the shared selection', async () => {
    component.reviewHostId.set('host-1');
    component.selection.hostIds.set(['another-host']);
    component.selection.groupIds.set(['fleet']);
    await component.preview();
    expect(service.preview).toHaveBeenCalledExactlyOnceWith({ hostIds: ['host-1'], groupIds: [] });
    expect(component.selection.snapshot()).toEqual({ hostIds: ['another-host'], groupIds: ['fleet'] });

    service.latest.mockResolvedValue(review);
    await component.poll();
    component.reviewHostId.set('another-host');
    component.acknowledged.set(true);
    await component.apply();
    expect(service.apply).not.toHaveBeenCalled();
  });
  it('clears acknowledgement when a different review is loaded and blocks stale results', async () => {
    service.latest.mockResolvedValue(review); await component.poll(); component.acknowledged.set(true);
    service.latest.mockResolvedValue({ ...review, id: 'review-2' }); await component.poll();
    expect(component.acknowledged()).toBe(false);
    component.acknowledged.set(true); service.latest.mockRejectedValue('IPC unavailable'); await component.poll();
    await component.apply(); expect(service.apply).not.toHaveBeenCalled();
  });
  it('only refreshes an unconfirmed outcome and never resubmits it', async () => {
    service.latest.mockResolvedValue({ ...review, phase: 'finished', results: [{ ...review.results[0], state: 'unknown' }] });
    await component.poll(); component.selection.hostIds.set(['host-1']); component.acknowledged.set(true);
    await component.preview(); await component.apply(); await component.refresh();
    expect(service.preview).not.toHaveBeenCalled(); expect(service.apply).not.toHaveBeenCalled();
    expect(service.refresh).toHaveBeenCalledExactlyOnceWith(review.id);
  });
  it('leaves an active reboot running when navigating away', async () => {
    service.latest.mockResolvedValue({ ...review, phase: 'apply', active: true }); await component.poll();
    fixture.destroy(); expect(service.stop).not.toHaveBeenCalled();
  });
});
