import { TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { MaintenanceTemplates } from './maintenance-templates';
import { ReviewReminders } from './review-reminders';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), isTauri: () => false }));

it('deduplicates reminders and opens the correct template without dispatching', async () => {
  const navigate = vi.fn();
  const storage = new Map<string, string>();
  vi.stubGlobal('localStorage', { getItem: (key: string) => storage.get(key), setItem: (key: string, value: string) => storage.set(key, value) });
  try {
    TestBed.configureTestingModule({ providers: [
      { provide: Router, useValue: { navigate } }, { provide: HostsService, useValue: { desktop: false } },
    ] });
    vi.mocked(invoke).mockResolvedValue(true);
    const store = TestBed.inject(MaintenanceTemplates);
    const reminders = TestBed.inject(ReviewReminders);
    const now = Date.parse('2026-12-07T10:00Z');
    store.save({ name: 'Weekly', action: 'kernel', targets: { hostIds: ['one'], groupIds: [] },
      policy: { window: null, minimumHealthy: 1, size: 1, failureLimit: 1, canary: '' } });
    store.updateSchedule({ ...store.entries()[0], schedule: { time: '10:00', zone: 'UTC', weekday: 1, since: now - 60000 } });
    reminders.check(now);
    reminders.check(now + 1000);
    await Promise.resolve();
    expect(invoke).toHaveBeenCalledExactlyOnceWith('notify_maintenance', { action: 'kernel', outcome: 'review' });
    expect(navigate).toHaveBeenCalledExactlyOnceWith(['/automation', 'packages']);
    expect(store.focus()?.name).toBe('Weekly');
    expect(new MaintenanceTemplates().entries()[0].schedule?.last).toBe(now);
  } finally { vi.unstubAllGlobals(); }
});
