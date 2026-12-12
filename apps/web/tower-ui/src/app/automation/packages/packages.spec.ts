import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { HostsService } from '../../hosts/hosts.service';
import { AutomationService } from '../automation.service';
import { Packages } from './packages';
import { PackageRun, PackageUpdatesService } from './package-updates.service';

const review: PackageRun = {
  id: 'preview-1', targetLabel: 'Ubuntu servers', phase: 'review', active: false, stopRequested: false,
  results: [{ host: { id: 'host-1', settings: { name: 'Ubuntu', address: '192.0.2.1', username: 'root', port: 22,
    authentication: { kind: 'keyFile', filename: 'key' } } }, state: 'ready', message: 'Ready', rebootRequired: false,
    plan: { os: 'Ubuntu 24.04', createdAt: 1, failedServices: [], deferred: ['linux-image-generic'],
      packages: [{ name: 'curl:amd64', fromVersion: '1', toVersion: '2' }] } }],
};

describe('Ubuntu package updates', () => {
  let fixture: ComponentFixture<Packages>;
  let component: Packages;
  let service: Record<'simulate' | 'latest' | 'preview' | 'apply' | 'refresh' | 'stop', ReturnType<typeof vi.fn>>;
  beforeEach(async () => {
    service = { simulate: vi.fn(), latest: vi.fn().mockResolvedValue(null), preview: vi.fn().mockResolvedValue(review),
      apply: vi.fn().mockResolvedValue({ ...review, phase: 'apply', active: true }),
      refresh: vi.fn().mockResolvedValue(review), stop: vi.fn().mockResolvedValue(undefined) };
    await TestBed.configureTestingModule({ imports: [Packages], providers: [provideRouter([]),
      { provide: PackageUpdatesService, useValue: service },
      { provide: HostsService, useValue: { desktop: true, list: vi.fn().mockResolvedValue([review.results[0].host]) } },
      { provide: AutomationService, useValue: { groups: vi.fn().mockResolvedValue([]) } },
    ] }).compileComponents();
    fixture = TestBed.createComponent(Packages); component = fixture.componentInstance;
    await fixture.whenStable();
  });
  afterEach(() => fixture.destroy());

  it('links every handover group to the exact host and maintenance run during a rollout', async () => {
    const results = ['failed', 'skipped', 'unknown', 'successful', 'ready', 'running'].map(state => ({
      ...review.results[0], state, host: { ...review.results[0].host, id: state },
    }));
    service.latest.mockResolvedValue({ ...review, phase: 'apply', active: true, results });
    await component.poll(); fixture.detectChanges();
    const summary = fixture.nativeElement.querySelector('tower-rollout-summary');
    for (const label of ['Unresolved (2)', 'Completed (1)', 'Failed (1)', 'Queued (1)', 'Skipped (1)']) {
      expect(summary.textContent).toContain(label);
    }
    for (const result of results) {
      expect(summary.querySelector('a[href="/hosts/' + result.host.id + '?run=' + review.id + '"]')).toBeTruthy();
    }
    expect(summary.textContent).not.toContain('Preview failed hosts');
  });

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

  it('blocks shared domains and submits the reviewed limits for compatible batches', async () => {
    const results = ['1','2'].map(id => {
      const row = structuredClone(review.results[0]);
      row.host.id = id;
      row.host.settings.tags = ['shared', id];
      return row;
    });
    service.latest.mockResolvedValue({ ...review, results });
    await component.poll();
    component.changeBatchSize(2); component.tagLimit.set(1);
    expect(component.domainConflict()).toContain('tag shared');
    await component.apply();
    expect(service.apply).not.toHaveBeenCalled();
    component.tagLimit.set(2); component.groupLimit.set(1);
    component.selection.groups.set([{ id: 'ops', name: 'DB', memberIds: ['1','2'] }]);
    expect(component.domainConflict()).toContain('group DB');
    component.selection.groups.set([{ id: 'ops', name: 'DB', memberIds: ['1'] }]);
    await component.apply();
    expect(service.apply).toHaveBeenCalledExactlyOnceWith(review.id, undefined, undefined,
      { size: 2, failureLimit: 1, tagLimit: 2, groupLimit: 1 });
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
      component.changeBatchSize(3);
      component.saveTemplate('Weekly');
      const [item] = component.templates.entries();
      expect(item.targets).toEqual({ groupIds: ['group'], hostIds: [] });
      expect(item.action).toBe('packages');
      expect([...storage.values()].join('')).not.toContain('192.0.2.1');
      expect([...storage.values()].join('')).not.toContain(review.id);
      component.maintenanceWindow.set(null);
      fixture.detectChanges();
      component.changeBatchSize(1);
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
      expect(component.batchSize()).toBe(3);
    } finally { vi.unstubAllGlobals(); }
  });

  it('distinguishes installed database problems from a plan conflict', async () => {
    for (const message of ['dpkg --audit reported package database problems.', 'The package database contains an unfinished transaction.',
      'Installed packages have broken dependencies.', 'The update plan conflicts with deferred or held packages.']) {
      service.latest.mockResolvedValue({ ...review, phase: 'finished', results: [{ ...review.results[0], state: 'failed', message, plan: null }] });
      await component.poll();
      fixture.detectChanges();
      expect(fixture.nativeElement.textContent.includes('apt-get --simulate')).toBe(!message.includes('plan conflicts'));
      expect(component.canApply()).toBe(false);
    }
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

  it('requires explicit targets, previews only, and consumes only submitted choices', async () => {
    await component.preview(); expect(service.preview).not.toHaveBeenCalled();
    component.selection.hostIds.set(['host-1']);
    service.latest.mockResolvedValue(review);
    await component.preview();
    expect(service.preview).toHaveBeenCalledExactlyOnceWith({ hostIds: ['host-1'], groupIds: [] });
    expect(component.selection.hostIds()).toEqual([]);
    expect(service.apply).not.toHaveBeenCalled();
    expect(component.canApply()).toBe(true);
  });
  it('applies the reviewed run ID regardless of new inventory selections', async () => {
    service.latest.mockResolvedValue(review); await component.poll();
    component.selection.hostIds.set(['different-host']);
    await component.apply();
    expect(service.apply).toHaveBeenCalledExactlyOnceWith('preview-1');
  });
  it('blocks apply without a complete preview or when status is stale', async () => {
    await component.apply(); expect(service.apply).not.toHaveBeenCalled();
    service.latest.mockResolvedValue({ ...review, results: [{ ...review.results[0], state: 'failed' }] });
    await component.poll(); expect(component.canApply()).toBe(false);
    service.latest.mockResolvedValue(review); await component.poll();
    service.latest.mockRejectedValue('IPC unavailable'); await component.poll();
    await component.apply(); expect(service.apply).not.toHaveBeenCalled();
  });
  it('blocks new previews while the remote outcome is unconfirmed', async () => {
    service.latest.mockResolvedValue({ ...review, phase: 'finished', results: [{ ...review.results[0], state: 'unknown' }] });
    await component.poll(); component.selection.hostIds.set(['host-1']);
    expect(component.canPreview()).toBe(false);
    await component.preview(); expect(service.preview).not.toHaveBeenCalled();
    await component.refresh(); expect(service.refresh).toHaveBeenCalledExactlyOnceWith(review.id);
    expect(service.apply).not.toHaveBeenCalled();
  });
  it('keeps selection on preview failure and blocks duplicate dispatch', async () => {
    component.selection.hostIds.set(['host-1']);
    let reject!: (error: string) => void;
    service.preview.mockImplementation(() => new Promise((_, fail) => { reject = fail; }));
    const pending = component.preview(); await component.preview();
    reject('Sudo unavailable'); await pending;
    expect(service.preview).toHaveBeenCalledTimes(1);
    expect(component.selection.hostIds()).toEqual(['host-1']);
    expect(component.error()).toContain('Sudo unavailable');
  });
  it('does not cancel an installation on navigation and ignores stale polls', async () => {
    let resolve!: (run: PackageRun) => void;
    service.latest.mockImplementation(() => new Promise<PackageRun>(done => { resolve = done; }));
    const pending = component.poll(); fixture.destroy(); resolve(review); await pending;
    expect(component.run()).toBeNull(); expect(service.stop).not.toHaveBeenCalled();
  });
  it('shows reviewed package versions, exclusions and explicit apply', async () => {
    service.latest.mockResolvedValue(review); await component.poll(); fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('curl:amd64'); expect(text).toContain('linux-image-generic');
    expect(text).toContain('Updates may restart services');
    expect(text).toContain('Apply reviewed updates to 1 host');
  });
  it('opens deferred groups with one explanation per reason and a legacy fallback', async () => {
    const plan = { ...review.results[0].plan, deferred: ['a', 'b', 'c', 'd', 'e', 'f', 'g'],
      deferredReasons: { a: 'held', b: 'protected', c: 'protected', d: 'phased', e: 'dependencies', f: 'future' } };
    service.latest.mockResolvedValue({ ...review, results: [{ ...review.results[0], plan }] });
    await component.poll(); fixture.detectChanges();
    const groups = Array.from(fixture.nativeElement.querySelectorAll('details[open] section'), (el: HTMLElement) =>
      [el.querySelector('strong')?.textContent, Array.from(el.querySelectorAll('li'), li => li.textContent)]);
    expect(groups).toEqual([['Held (1)', ['a']], ['Protected (2)', ['b', 'c']], ['Phased rollout (1)', ['d']],
      ['Dependency changes (1)', ['e']], ['Reason unavailable (2)', ['f', 'g']]]);
  });

  it('distinguishes dropped candidates from uninstalls and shows previous versions', async () => {
    const reviewChanges = { added: ['libnew'], removed: ['libold'], changed: [{ name: 'curl:amd64', fromVersion: '1', toVersion: '1.5' }] };
    service.latest.mockResolvedValue({ ...review, results: [{ ...review.results[0], reviewChanges }] });
    await component.poll(); fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Added to the plan · libnew');
    expect(text).toContain('Left the plan · libold. No uninstall requested.');
    expect(text).toContain('curl:amd64 previously 1 → 1.5');
  });

  it('only simulates dependency changes and never offers apply', async () => {
    const plan = { ...review.results[0].plan, packages: [], deferred: [], dependencyReview: [
      { action: 'install', name: 'libnew', toVersion: '1' },
      { action: 'remove', name: 'linux-image-test', fromVersion: '2', protected: true },
    ] };
    const simulation = { ...review, dependencies: true, results: [{ ...review.results[0], plan }] };
    service.simulate.mockResolvedValue(simulation);
    service.latest.mockResolvedValue(simulation);
    component.selection.hostIds.set(['host-1']);
    await component.preview('dependencies'); fixture.detectChanges();
    expect(service.simulate).toHaveBeenCalledOnce();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('install · libnew');
    expect(text).toContain('remove · linux-image-test');
    expect(text).toContain('Protected · blocked');
    expect(text).not.toContain('No package updates available');
    expect(text).not.toContain('Apply reviewed updates');
    await component.apply();
    expect(service.apply).not.toHaveBeenCalled();
  });

  it('displays every post-install mismatch alongside the approved version', async () => {
    const plan = { ...review.results[0].plan, packages: ['a', 'b', 'c', 'd'].map(name => ({ name, fromVersion: '1', toVersion: '2' })) };
    service.latest.mockResolvedValue({ ...review, phase: 'finished', results: [{ ...review.results[0], state: 'failed',
      plan, installedVersions: { a: '2', b: null, c: '1' } }] });
    await component.poll(); fixture.detectChanges();
    const text = fixture.nativeElement.textContent.replace(/\s+/g, ' ');
    expect(text).toContain('a · approved 2 · Verified');
    expect(text).toContain('b · approved 2 · Missing');
    expect(text).toContain('c · approved 2 · Mismatch · installed 1');
    expect(text).toContain('d · approved 2 · Unconfirmed');
  });

  it('requires a kernel track and an expected entry before approval', async () => {
    service.latest.mockResolvedValue({ ...review, kernel: true });
    await component.poll(); expect(component.canApply()).toBe(false);
    const plan = { ...review.results[0].plan, bootRequiredMiB: 512, kernelFlavor: 'generic', runningKernel: '6.8.0-41-generic', bootTarget: '6.8.0-42-generic' };
    service.latest.mockResolvedValue({ ...review, kernel: true, results: [{ ...review.results[0], plan }] });
    await component.poll(); fixture.detectChanges();
    expect(component.canApply()).toBe(true);
    expect(fixture.nativeElement.textContent).toContain('Ubuntu flavor · generic');
    expect(fixture.nativeElement.textContent).toContain('GRUB fallback verified · 512 MiB required');
    expect(fixture.nativeElement.textContent).toContain('Expected boot entry · Linux 6.8.0-42-generic');
  });

  it.each([true, false])('explains a completed empty preview with deferred packages: %s', async (hasDeferred) => {
    const result = structuredClone(review.results[0]);
    result.plan!.packages = [];
    result.plan!.deferred = hasDeferred ? ['linux-firmware:amd64', 'software-properties-common:amd64'] : [];
    service.latest.mockResolvedValue({ ...review, results: [result] });
    await component.poll(); fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Preview complete · nothing to apply');
    expect(text).toContain(hasDeferred ? 'No updates can be applied by this task' : 'No package updates available');
    expect(text).toContain(hasDeferred ? 'Updates deferred' : 'Up to date');
    expect(text).not.toContain('Ready for review');
    expect(text).not.toContain('Updates may restart services');
    expect(text).not.toContain('Apply reviewed updates');
    if (hasDeferred) {
      expect(text).toContain('All 2 available package updates are deferred');
      expect(text).not.toContain('Up to date');
    }
    await component.apply();
    expect(service.apply).not.toHaveBeenCalled();
  });
  it('keeps apply available when another host has eligible updates', async () => {
    const empty = structuredClone(review.results[0]);
    empty.host.id = 'host-2'; empty.plan!.packages = [];
    service.latest.mockResolvedValue({ ...review, results: [...review.results, empty] });
    await component.poll(); fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Updates deferred');
    expect(fixture.nativeElement.textContent).toContain('Apply reviewed updates to 2 hosts');
    expect(fixture.nativeElement.textContent).not.toContain('nothing to apply');
    expect(component.canApply()).toBe(true);
  });
  it('offers stop after current host, not immediate cancellation', async () => {
    service.latest.mockResolvedValue({ ...review, phase: 'apply', active: true });
    await component.poll(); await component.stop();
    expect(service.stop).toHaveBeenCalledExactlyOnceWith(review.id);
  });
  it('does not run desktop commands in a browser', async () => {
    fixture.destroy(); TestBed.resetTestingModule(); service.latest.mockClear();
    await TestBed.configureTestingModule({ imports: [Packages], providers: [provideRouter([]),
      { provide: PackageUpdatesService, useValue: service }, { provide: HostsService, useValue: { desktop: false } },
      { provide: AutomationService, useValue: {} },
    ] }).compileComponents();
    fixture = TestBed.createComponent(Packages); await fixture.whenStable();
    expect(service.latest).not.toHaveBeenCalled();
    expect(fixture.nativeElement.textContent).toContain('Open Admin-Tower for Linux');
  });
});
