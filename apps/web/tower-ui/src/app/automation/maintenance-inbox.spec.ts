import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { connectionKey, Host, HostsService } from '../hosts/hosts.service';
import { MaintenanceInbox } from './maintenance-inbox';
import { PackageUpdatesService } from './packages/package-updates.service';
import { RebootsService } from './reboot/reboots.service';

describe('Maintenance inbox', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('links observed and unresolved findings to their review or evidence without dispatching', async () => {
    const host: Host = { id: 'guest', settings: { name: 'Ubuntu', address: '192.0.2.1', port: 22,
      username: 'admin', authentication: { kind: 'keyFile', filename: 'fixture' } } };
    const collectedAt = 1700000000;
    const hosts = {
      desktop: true, list: vi.fn().mockResolvedValue([host]),
      systemInfo: signal({ guest: { settings: connectionKey(host), updatedAt: collectedAt * 1000, error: 'Offline',
        health: { collectedAt, rebootRequired: true, failedServices: 2 } } }),
    };
    const packages = { latest: vi.fn().mockResolvedValue({
      id: 'pkg', results: [{ host, state: 'unknown', plan: { createdAt: collectedAt } }],
    }), apply: vi.fn() };
    const reboots = { latest: vi.fn().mockResolvedValue(null), apply: vi.fn() };
    const invoke = vi.fn().mockResolvedValue(null);
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    await TestBed.configureTestingModule({ imports: [MaintenanceInbox], providers: [
      provideRouter([]), { provide: HostsService, useValue: hosts },
      { provide: PackageUpdatesService, useValue: packages }, { provide: RebootsService, useValue: reboots },
    ] }).compileComponents();
    const fixture = TestBed.createComponent(MaintenanceInbox);
    await fixture.componentInstance.ngOnInit();
    fixture.detectChanges();
    await fixture.whenStable();
    const links = [...fixture.nativeElement.querySelectorAll('li a')] as HTMLAnchorElement[];
    expect(links.map(link => link.getAttribute('href'))).toEqual([
      '/automation/packages', '/hosts/guest', '/automation/reboot?host=guest', '/hosts/guest?tab=services',
    ]);
    expect(fixture.componentInstance.findings().every(finding => finding.timestamp === collectedAt * 1000)).toBe(true);
    expect(packages.apply).not.toHaveBeenCalled();
    expect(reboots.apply).not.toHaveBeenCalled();
    expect(invoke.mock.calls.every(([command]) => command === 'latest_release_upgrade')).toBe(true);
  });
});
