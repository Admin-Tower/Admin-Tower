import type { Page } from '@playwright/test';

/** Exercise Tauri channel delivery against each fixture's existing single-host probe. */
export async function inventoryBatch(page: Page) {
  await page.addInitScript(() => {
    type Native = {
      invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
      transformCallback(callback: (value: unknown) => void): number;
      unregisterCallback(id: number): void;
    };
    let calls = 0;
    let native: Native;
    const callbacks = new Map<number, (value: unknown) => void>();
    let serial = 0;
    function install(value: Native) {
      native = value;
      const single = value.invoke.bind(value);
      value.transformCallback = callback => { callbacks.set(++serial, callback); return serial; };
      value.unregisterCallback = id => { callbacks.delete(id); };
      value.invoke = async (command, args) => {
        if (command === 'host_system_info') calls++;
        if (command !== 'host_system_batch') return single(command, args);
        calls++;
        const callback = callbacks.get((args['progress'] as { id: number }).id);
        if (!callback) throw new Error('Missing progress channel');
        let index = 0;
        await Promise.all((args['ids'] as string[]).map(async id => {
          try {
            const Ok = await single('host_system_info', { id });
            callback({ index: index++, message: { id, result: { Ok } } });
          } catch (error) {
            callback({ index: index++, message: { id, result: { Err: error instanceof Error ? error.message : String(error) } } });
          }
        }));
        callback({ index, end: true });
      };
    }
    const existing = (window as unknown as { __TAURI_INTERNALS__?: Native }).__TAURI_INTERNALS__;
    Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, get: () => native, set: install });
    if (existing) install(existing);
    Object.assign(window, { inventoryCalls: () => calls });
  });
}
