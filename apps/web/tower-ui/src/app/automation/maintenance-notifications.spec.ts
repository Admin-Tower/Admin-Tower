import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { HostsService } from '../hosts/hosts.service';
import { PackageUpdatesService } from './packages/package-updates.service';
import { RebootsService } from './reboot/reboots.service';
import { MaintenanceNotifications, NOTIFICATION_IPC, readNotices } from './maintenance-notifications';


describe('maintenance notifications', () => {
  beforeEach(() => {
    const data = new Map<string, string>();
    vi.stubGlobal("localStorage", { getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => data.set(key, value), removeItem: (key: string) => data.delete(key) });
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it.each([['successful', 'completed'], ['failed', 'blocked'], ['unknown', 'unresolved']] as const)(
    'independently mutes and restores %s alerts', async (state, outcome) => {
      vi.useFakeTimers();
      const invoke = vi.fn();
      let id = 'initial';
      TestBed.configureTestingModule({ providers: [
        provideRouter([]), { provide: NOTIFICATION_IPC, useValue: invoke }, { provide: HostsService, useValue: { desktop: true } },
        { provide: PackageUpdatesService, useValue: { latest: async () => ({ id, results: [{ host: { id: 'alpha' }, state }] }) } },
        { provide: RebootsService, useValue: { latest: async () => null } },
      ] });
      const service = TestBed.inject(MaintenanceNotifications);
      service.toggleOutcome(outcome);
      expect(service.selected()).toHaveLength(2);
      service.toggle();
      await vi.advanceTimersByTimeAsync(1);
      id = 'muted';
      await vi.advanceTimersByTimeAsync(6000);
      expect(invoke).not.toHaveBeenCalledWith('notify_maintenance', expect.anything());
      service.toggleOutcome(outcome);
      id = 'enabled';
      await vi.advanceTimersByTimeAsync(6000);
      expect(invoke).toHaveBeenCalledWith('notify_maintenance', { action: 'packages', outcome });
      expect(readNotices().map(item => [item.host, item.run, item.outcome])).toEqual([
        ['alpha', 'enabled', outcome], ['alpha', 'muted', outcome],
      ]);
      service.saveHistory([]);
      expect(readNotices()).toEqual([]);
      service.toggle();
    });
});
