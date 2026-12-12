import { inventoryBatch } from './inventory-batch';
import { expect, test } from '@playwright/test';

test.beforeEach(async ({ page }) => inventoryBatch(page));

test.skip(process.env['AT_INVENTORY_REFRESH_PROFILE'] !== '1', 'Run explicitly to measure the timed refresh window.');

for (const size of [10, 50, 200]) {
  test(`profiles background refresh with ${size} simulated hosts`, async ({ page, context }, testInfo) => {
    test.setTimeout(110_000);
    await page.addInitScript(count => {
      const hosts = Array.from({ length: count }, (_, index) => ({
        id: `host-${index}`, settings: { name: `Server ${index}`, address: `host-${index}.example.invalid`,
          username: 'operator', port: 22, authentication: { kind: 'keyFile', filename: 'fixture' } },
      }));
      let requests = 0;
      let responseBytes = 0;
      const response = {
        collectedAt: Date.now() / 1000, sections: [
          { id: 'system', status: 'ok', output: 'PRETTY_NAME="Ubuntu 24.04 LTS"' },
        ],
      };
      Object.assign(window, {
        isTauri: true,
        fixtureMetrics: () => ({ requests, responseBytes }),
        __TAURI_INTERNALS__: {
          invoke: async (command: string) => {
            if (command === 'list_hosts') return hosts;
            if (command === 'host_system_info') {
              await new Promise(resolve => setTimeout(resolve, 10));
              response.collectedAt = Date.now() / 1000;
              ++requests;
              responseBytes += new TextEncoder().encode(JSON.stringify(response)).length;
              return response;
            }
            if (command === 'list_identities') return { agentIdentities: [], keyFiles: [] };
            if (command === 'latest_ping' || command === 'latest_reboots') return null;
            return [];
          },
        },
      });
    }, size);
    const session = await context.newCDPSession(page);
    await session.send('Performance.enable');
    let transferBytes = 0;
    await session.send('Network.enable');
    session.on('Network.loadingFinished', event => { transferBytes += event.encodedDataLength; });
    const nativeMetrics = () => page.evaluate(() => (window as unknown as {
      fixtureMetrics: () => { requests: number; responseBytes: number };
    }).fixtureMetrics());
    const rendererMetrics = async () => new Map((await session.send('Performance.getMetrics')).metrics.map(metric => [metric.name, metric.value]));
    await page.goto('/hosts');
    await expect.poll(async () => (await nativeMetrics()).requests).toBe(size);
    const before = await rendererMetrics();
    const beforeIpc = await nativeMetrics();
    const beforeTransfer = transferBytes;
    const start = Date.now();
    await expect.poll(async () => (await nativeMetrics()).requests, { timeout: 90_000, intervals: [1000] })
      .toBeGreaterThanOrEqual(2 * size);
    const after = await rendererMetrics();
    const afterIpc = await nativeMetrics();
    const report = { size, intervalSeconds: (Date.now() - start) / 1000,
      rendererTaskCpuMs: Math.round(((after.get('TaskDuration') ?? 0) - (before.get('TaskDuration') ?? 0)) * 1000),
      jsHeapUsedMiB: Number(((after.get('JSHeapUsedSize') ?? 0) / 1048576).toFixed(2)),
      backgroundRequests: afterIpc.requests - beforeIpc.requests,
      simulatedResponseBytes: afterIpc.responseBytes - beforeIpc.responseBytes,
      browserNetworkBytes: transferBytes - beforeTransfer,
    };
    console.log(`Inventory refresh profile ${JSON.stringify(report)}`);
    await testInfo.attach('inventory-refresh-profile', { body: JSON.stringify(report), contentType: 'application/json' });
    await session.detach();
  });
}
