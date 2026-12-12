import { failedUnits, recordFailures } from './service-history';
import { HostOverview } from '../hosts/hosts.service';

it('compares two complete failure sets and isolates each endpoint', () => {
  const storage = new Map<string, string>();
  vi.stubGlobal('localStorage', { getItem: (key: string) => storage.get(key),
    setItem: (key: string, value: string) => storage.set(key, value) });
  try {
    recordFailures('a', { time: 1, units: ['old.service', 'same.service'] });
    expect(recordFailures('b', { time: 2, units: [] })?.since).toBeNull();
    expect(recordFailures('a', { time: 2, units: ['new.service', 'same.service'] }))
      .toEqual({ time: 2, since: 1, added: ['new.service'], resolved: ['old.service'] });
    expect(recordFailures('a', { time: 1, units: [] })).toBeNull();
    expect(recordFailures('a', { time: 3, units: [] })?.resolved).toEqual(['new.service', 'same.service']);
  } finally { vi.unstubAllGlobals(); }
});

it('rejects partial, denied or malformed data and allows a verified empty list', () => {
  const snapshot: HostOverview = { collectedAt: 1, elevated: false, supported: true,
    sections: [{ id: 'failedServices', output: '', status: 'ok', truncated: true }] };
  expect(failedUnits(snapshot)).toBeNull();
  snapshot.sections[0].truncated = false;
  expect(failedUnits(snapshot)?.units).toEqual([]);
  snapshot.sections[0].output = 'broken';
  expect(failedUnits(snapshot)).toBeNull();
  snapshot.sections[0].output = '× worker.service loaded failed failed Worker';
  expect(failedUnits(snapshot)?.units).toEqual(['worker.service']);
  snapshot.sections[0].status = 'denied';
  expect(failedUnits(snapshot)).toBeNull();
});
