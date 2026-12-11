import { TestBed } from '@angular/core/testing';
import { Host, HostsService, PortScanRun } from './hosts.service';
import { InventorySelection } from './inventory-selection.service';
import { PortScans } from './port-scans.service';

const host: Host = { id: 'one', settings: { name: 'One', address: '192.0.2.1', port: 22, username: 'root', authentication: { kind: 'keyFile', filename: 'id_ed25519' } } };
const run: PortScanRun = { id: 'scan', hostId: 'one', address: '192.0.2.1', sshPort: 22, scope: 'common', active: false, error: '', logs: '', snapshot: {
  filteredPorts: ['80–113'], ports: [{ port: 22, service: 'ssh' }], counts: { open: 1, filtered: 34 }, total: 35, truncated: false,
  address: '192.0.2.1', sourceAddress: '192.0.2.2', origin: 'desktop', scope: 'common', selection: '22,80,443', scannedAt: 1000,
} };

describe('PortScans', () => {
  let scans: PortScans;
  let api: { desktop: boolean; portScans: ReturnType<typeof vi.fn>; startPortScan: ReturnType<typeof vi.fn>; latestPortScan: ReturnType<typeof vi.fn> };
  beforeEach(() => {
    api = { desktop: true, portScans: vi.fn().mockResolvedValue([run]), startPortScan: vi.fn().mockResolvedValue(run), latestPortScan: vi.fn() };
    TestBed.configureTestingModule({ providers: [{ provide: HostsService, useValue: api }] });
    scans = TestBed.inject(PortScans);
  });
  it('does not dispatch scans from the UI and caches results independently of display names and SSH identity', async () => {
    expect(api.startPortScan).not.toHaveBeenCalled();
    expect(scans.summary(host)).toBe('Waiting to scan…');
    await scans.start(host);
    expect(api.startPortScan).toHaveBeenCalledExactlyOnceWith('one', 'common');
    expect(scans.summary({ ...host, settings: { ...host.settings, name: 'Renamed', username: 'other' } })).toBe('1 open · 34 filtered');
    expect(scans.current({ ...host, settings: { ...host.settings, address: '192.0.2.3' } })).toBeUndefined();
    expect(scans.current({ ...host, settings: { ...host.settings, port: 2222 } })).toBeUndefined();
  });
  it('observes automatic scans for every saved host without dispatching scans', async () => {
    vi.useFakeTimers();
    try {
      TestBed.inject(InventorySelection).hosts.set([host, { ...host, id: 'two' }]);
      api.portScans.mockResolvedValue([run, { ...run, hostId: 'two' }]);
      TestBed.tick();
      await vi.advanceTimersByTimeAsync(0);
      expect(scans.runs()['two'].snapshot).toEqual(run.snapshot);
      expect(api.startPortScan).not.toHaveBeenCalled();
      api.portScans.mockResolvedValue([{ ...run, id: 'new', startedAt: 2, active: true }]);
      await vi.advanceTimersByTimeAsync(1000);
      expect(scans.pending().has('one')).toBe(true);
      expect(scans.summary(host)).toBe('1 open · 34 filtered');
      api.portScans.mockResolvedValue([run]);
      await vi.advanceTimersByTimeAsync(1000);
      expect(scans.runs()['one'].id).toBe('new');
    } finally { vi.useRealTimers(); }
  });
  it('keeps other hosts independent and prevents duplicate starts while polling', async () => {
    vi.useFakeTimers();
    try {
      api.startPortScan.mockImplementation(async (id: string) => ({ ...run, hostId: id, active: true }));
      api.latestPortScan.mockImplementation(async (id: string) => ({ ...run, hostId: id }));
      await scans.start(host);
      await scans.start(host);
      await scans.start({ ...host, id: 'two' }, 'full');
      expect(api.startPortScan).toHaveBeenCalledTimes(2);
      expect(scans.pending().size).toBe(2);
      await vi.advanceTimersByTimeAsync(1000);
      expect(scans.pending().size).toBe(0);
      expect(scans.runs()['one'].snapshot).toEqual(run.snapshot);
      expect(scans.runs()['two'].snapshot).toEqual(run.snapshot);
    } finally { vi.useRealTimers(); }
  });
  it('retains last successful results when dispatch or scanning fails', async () => {
    await scans.start(host);
    api.startPortScan.mockRejectedValue(new Error('Install nmap'));
    await scans.start(host);
    expect(scans.summary(host)).toBe('1 open · 34 filtered');
    expect(scans.errors()['one']).toContain('Install nmap');
    api.startPortScan.mockResolvedValue({ ...run, error: 'Scan timed out' });
    await scans.start(host);
    expect(scans.summary(host)).toBe('1 open · 34 filtered');
    expect(scans.current(host)?.error).toBe('Scan timed out');
  });
  it('distinguishes a filtered scan from never scanned or failed and only retries observation', async () => {
    api.startPortScan.mockResolvedValue({ ...run, snapshot: null, active: true });
    vi.useFakeTimers();
    try {
      await scans.start(host);
      api.latestPortScan.mockRejectedValue(new Error('IPC interrupted'));
      await vi.advanceTimersByTimeAsync(1000);
      expect(scans.errors()['one']).toContain('IPC interrupted');
      api.latestPortScan.mockResolvedValue({ ...run, snapshot: { ...run.snapshot, ports: [], counts: { filtered: 35 } } });
      await scans.refresh(host.id);
      expect(scans.summary(host)).toBe('0 open · 35 filtered');
      expect(scans.current(host)?.snapshot?.counts['filtered']).toBe(35);
      expect(api.startPortScan).toHaveBeenCalledTimes(1);
    } finally { vi.useRealTimers(); }
  });
});
