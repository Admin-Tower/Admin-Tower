import { inventoryBatch } from './inventory-batch';
import { expect, test } from '@playwright/test';

test.beforeEach(async ({ page }) => inventoryBatch(page));

for (const size of [10, 50, 200]) {
  test(`inventory latency with ${size} simulated hosts`, async ({ page }, testInfo) => {
    await page.addInitScript(count => {
      const hosts = Array.from({ length: count }, (_, index) => ({
        id: `host-${index}`,
        settings: {
          name: `Server ${index.toString().padStart(3, '0')}`,
          address: `server-${index}.example.invalid`, username: 'admin', port: 22,
          authentication: { kind: 'keyFile', filename: 'fixture' },
        },
      }));
      let answered = 0;
      Object.assign(window, {
        isTauri: true,
        inventoryBenchmark: { answered: () => answered },
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: { hostId?: string } = {}) => {
            switch (command) {
              case 'list_hosts': return hosts;
              case 'list_host_groups':
              case 'list_terminals':
              case 'list_port_scans': return [];
              case 'latest_ping':
              case 'latest_reboots':
              case 'latest_quick_ping': return null;
              case 'list_identities': return { agentIdentities: [], keyFiles: ['fixture'], agentError: null, keyError: null };
              case 'host_system_info':
                await new Promise(resolve => setTimeout(resolve, 10));
                answered++;
                return { collectedAt: 1, supported: true, elevated: false, sections: [
                  { id: 'system', status: 'ok', truncated: false, output: 'PRETTY_NAME="Ubuntu 24.04 LTS"\nHostname: fixture' },
                ] };
              case 'start_quick_ping': {
                await new Promise(resolve => setTimeout(resolve, 20));
                return { id: 'ping', active: false, elapsedMs: 20, targetLabel: 'Fixture',
                  message: '', logs: '', results: [{ host: hosts.find(host => host.id === args.hostId),
                    outcome: 'successful', diagnostics: '' }] };
              }
              default: throw new Error(`Unexpected fixture command: ${command}`);
            }
          },
        },
      });
    }, size);

    const coldStart = performance.now();
    await page.goto('/hosts');
    await expect(page.getByRole('heading', { name: 'Server 000', exact: true })).toBeVisible();
    const firstRowMs = performance.now() - coldStart;
    const answered = () => page.evaluate(() => (window as unknown as {
      inventoryBenchmark: { answered(): number };
    }).inventoryBenchmark.answered());
    await expect.poll(answered, { timeout: 20_000 }).toBeGreaterThanOrEqual(size);
    await expect(page.locator('.os-summary').filter({ hasText: 'Ubuntu 24.04 LTS' })).toHaveCount(Math.min(size, 40));
    const allFactsMs = performance.now() - coldStart;
    const nativeCalls = await page.evaluate(() => (window as unknown as { inventoryCalls(): number }).inventoryCalls());
    if (size === 200) expect(nativeCalls).toBeLessThan(100);
    const beforeRefresh = await answered();
    const refresh = performance.now();
    await page.getByRole('button', { name: 'Refresh', exact: true }).click();
    await expect.poll(answered, { timeout: 20_000 }).toBeGreaterThanOrEqual(beforeRefresh + size);
    const refreshFactsMs = performance.now() - refresh;
    const ping = performance.now();
    await page.getByRole('button', { name: 'Ping Server 000', exact: true }).click();
    await expect(page.locator('[data-ping-status="successful"]').first()).toBeVisible();
    const quickPingMs = performance.now() - ping;
    if (size === 200) {
      const list = page.getByRole('list', { name: 'Saved hosts' });
      await list.focus();
      for (let index = 1; index < 5; index++) {
        await page.keyboard.press('PageDown');
        await expect(list.getByRole('listitem')).toHaveCount(40);
        await expect(list.getByRole('heading', { name: `Server ${(index * 40).toString().padStart(3, '0')}` })).toBeVisible();
      }
      const last = list.getByRole('checkbox', { name: /Select Server 199/ });
      await last.scrollIntoViewIfNeeded();
      await last.focus();
      await page.keyboard.press('Space');
      await expect(last).toBeChecked();
      await list.focus();
      await page.keyboard.press('PageUp');
      await expect(list.getByRole('heading', { name: 'Server 120' })).toBeVisible();
    }
    const report = { size, nativeCalls, firstRowMs, allFactsMs, refreshFactsMs, quickPingMs };
    if (process.env['AT_INVENTORY_PERF_GATE'] === '1') {
      expect(firstRowMs, 'first inventory row').toBeLessThan(4000);
      expect(allFactsMs, 'all inventory facts').toBeLessThan(12000);
      expect(refreshFactsMs, 'manual refresh').toBeLessThan(12000);
      expect(quickPingMs, 'quick ping visibility').toBeLessThan(2500);
    }
    console.log(`Inventory latency ${JSON.stringify(report)}`);
    await testInfo.attach('inventory-latency', { body: JSON.stringify(report), contentType: 'application/json' });
  });
}
