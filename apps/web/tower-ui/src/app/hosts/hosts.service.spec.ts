import { HostsService, Host, HostOverview } from './hosts.service';

const invoke = vi.fn();

describe('HostsService native boundary', () => {
  beforeEach(() => {
    invoke.mockReset();
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  });
  afterEach(() => vi.unstubAllGlobals());

  it('rejects browser operations without attempting IPC', async () => {
    vi.stubGlobal('isTauri', false);
    const service = new HostsService();
    await expect(service.list()).rejects.toThrow('Linux desktop');
    await expect(service.connect('host-id', 'xterm')).rejects.toThrow('Linux desktop');
    expect(invoke).not.toHaveBeenCalled();
  });

  it('deduplicates simultaneous OS queries for the same saved connection', async () => {
    vi.stubGlobal('isTauri', true);
    let finish!: (value: HostOverview) => void;
    invoke.mockImplementation(() => new Promise(resolve => { finish = resolve; }));
    const host: Host = { id: 'host-id', settings: { name: 'Host', address: '192.0.2.1', port: 22, username: 'root', authentication: { kind: 'keyFile', filename: 'key' } } };
    const service = new HostsService();
    const first = service.system(host);
    const second = service.system({ ...host });
    expect(first).toBe(second);
    expect(invoke).toHaveBeenCalledExactlyOnceWith('host_system_info', { id: host.id }, undefined);
    finish({ collectedAt: 1, elevated: false, supported: true, sections: [] });
    await first;
    service.system(host);
    expect(invoke).toHaveBeenCalledTimes(2);
    finish({ collectedAt: 2, elevated: false, supported: true, sections: [] });
  });

  it('uses a distinct in-flight probe when a saved connection changes', async () => {
    vi.stubGlobal('isTauri', true);
    invoke.mockResolvedValue({ collectedAt: 1, elevated: false, supported: true, sections: [] });
    const service = new HostsService();
    const host: Host = { id: 'host-id', settings: { name: 'Host', address: '192.0.2.1', port: 22,
      username: 'admin', authentication: { kind: 'keyFile', filename: 'key' } } };
    const previous = service.system(host);
    expect(service.system({ ...host, settings: { ...host.settings, name: 'New label' } })).toBe(previous);
    const revised = service.system({ ...host, settings: { ...host.settings, port: 2222 } });
    expect(revised).not.toBe(previous);
    expect(invoke).toHaveBeenCalledTimes(2);
    await Promise.all([previous, revised]);
  });

  it('sends only the saved ID and supported terminal selection when connecting', async () => {
    vi.stubGlobal('isTauri', true);
    const service = new HostsService();
    await service.connect('host-id', 'xterm');
    expect(invoke).toHaveBeenCalledExactlyOnceWith('connect_host', { id: 'host-id', terminal: 'xterm' }, undefined);
  });
});
