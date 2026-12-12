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
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledOnce());
    expect(invoke).toHaveBeenCalledExactlyOnceWith('host_system_info', { id: host.id }, undefined);
    finish({ collectedAt: 1, elevated: false, supported: true, sections: [] });
    await first;
    const third = service.system(host);
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
    finish({ collectedAt: 2, elevated: false, supported: true, sections: [] });
    await third;
  });

  it('streams independent batch outcomes while a slow host is still pending', async () => {
    vi.stubGlobal('isTauri', true);
    let send!: (data: unknown) => void;
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke, transformCallback: (callback: typeof send) => { send = callback; return 1; }, unregisterCallback: vi.fn() });
    let finish!: () => void;
    invoke.mockImplementation(() => new Promise<void>(resolve => { finish = resolve; }));
    const service = new HostsService();
    const requests = ['first', 'second', 'third', 'last'].map(id => service.system({ id, settings: {
      name: id, address: 'example.invalid', port: 22, username: 'admin', authentication: { kind: 'keyFile', filename: 'fixture' },
    } }));
    expect(invoke).toHaveBeenCalledOnce();
    expect(invoke.mock.calls[0][0]).toBe('host_system_batch');
    send({ index: 0, message: { id: 'second', result: { Err: 'unavailable' } } });
    await expect(requests[1]).rejects.toBe('unavailable');
    const Ok = { collectedAt: 42, sections: [] };
    send({ index: 1, message: { id: 'first', result: { Ok } } });
    await expect(requests[0]).resolves.toEqual(Ok);
    send({ index: 2, message: { id: 'third', result: { Ok } } });
    send({ index: 3, message: { id: 'last', result: { Ok } } });
    send({ index: 4, end: true });
    finish();
    await Promise.all(requests.slice(2));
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
    await Promise.all([previous, revised]);
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it('sends only the saved ID and supported terminal selection when connecting', async () => {
    vi.stubGlobal('isTauri', true);
    const service = new HostsService();
    await service.connect('host-id', 'xterm');
    expect(invoke).toHaveBeenCalledExactlyOnceWith('connect_host', { id: 'host-id', terminal: 'xterm' }, undefined);
  });
});
