import { inventoryBatch } from './inventory-batch';
import { expect, test } from '@playwright/test';

test.beforeEach(async ({ page }) => inventoryBatch(page));

test('browser clearly requires the Linux desktop app', async ({ page }) => {
  await page.goto('/hosts');
  await expect(page.getByRole('heading', { name: 'Open Admin-Tower for Linux' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add host', exact: true })).toHaveCount(0);
});

test.describe('inventory with mocked native IPC', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      type Host = { id: string; settings: { name: string; address: string; username: string; port: number; authentication: { kind: string; filename?: string; fingerprint?: string } } };
      Object.assign(window, {
        isTauri: true,
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: { id?: string; settings?: Host['settings']; terminal?: string; action?: { hostname: string }; hostId?: string; scope?: string } = {}) => {
            const hosts: Host[] = JSON.parse(localStorage.getItem('test-hosts') ?? '[]');
            const makeRun = (host: Host, scope: string) => {
                const run = { id: crypto.randomUUID(), startedAt: Date.now(), hostId: host.id, address: host.settings.address, sshPort: host.settings.port, active: false, scope: scope, error: '', logs: 'Ansible local scan complete', snapshot: {
                  filteredPorts: ['80–82'], ports: [{ port: 22, service: 'ssh' }, { port: 443, service: 'https' }], counts: { open: 2, closed: 30, filtered: 3 }, total: 35,
                  truncated: false, address: '192.0.2.10', origin: 'my-desktop', sourceAddress: '192.0.2.20', scope: scope, selection: '22,80,443', scannedAt: Date.now(),
                } };
              return run;
            };
            switch (command) {
              case 'list_port_scans': return hosts.map(host => {
                const cached = JSON.parse(localStorage.getItem('test-port-run-' + host.id) ?? 'null');
                const run = cached?.address === host.settings.address && cached?.sshPort === host.settings.port ? cached : makeRun(host, 'common');
                localStorage.setItem('test-port-run-' + host.id, JSON.stringify(run));
                return run;
              });
              case 'start_port_scan': {
                const previous = Number(localStorage.getItem('test-port-starts') ?? '0');
                localStorage.setItem('test-port-starts', String(previous + 1));
                if (localStorage.getItem('test-port-error')) throw new Error('Install nmap on the Admin-Tower machine');
                const host = hosts.find(host => host.id === args.hostId);
                const run = makeRun(host!, args.scope ?? 'common');
                localStorage.setItem('test-port-run-' + args.hostId, JSON.stringify(run));
                return run;
              }
              case 'review_host_action':
                localStorage.setItem('test-hostname', args.action?.hostname ?? '');
                return { id: 'rename', host: hosts.find(host => host.id === args.id) };
              case 'start_host_action': return { id: 'rename', hostId: 'production', state: 'succeeded', logs: 'ansible.builtin.hostname SUCCESS', overview: {
                sections: [{ id: 'system', status: 'ok', truncated: false, output: 'Hostname: ' + localStorage.getItem('test-hostname') }],
              } };
              case 'list_hosts': return hosts;
              case 'ansible_availability': return 'ansible [core 2.19.0]';
              case 'list_host_groups': return [];
              case 'start_quick_ping':
                return { id: 'first-ping', active: false, results: [{ host: hosts.find(h => h.id === args.hostId), outcome: 'successful', diagnostics: '' }] };
              case 'latest_ping':
              case 'latest_reboots': return null;
              case 'preview_reboots':
              case 'apply_reboots':
                sessionStorage.setItem('test-reboot-dispatch', command);
                throw new Error('Unexpected reboot action');
              case 'list_identities': return { agentIdentities: [], keyFiles: ['id_ed25519'], agentError: 'No SSH agent is available.', keyError: null };
              case 'list_terminals': return [{ id: 'xterm', label: 'xterm' }];
              case 'host_system_info':
              case 'inspect_host':
                if (localStorage.getItem('test-os-error')) throw new Error('Temporary SSH failure');
                if (args.id === 'staging') throw new Error('SSH authentication required.');
                return { collectedAt: 1, supported: true, elevated: false,
                  health: localStorage.getItem('test-fleet-health') && args.id === 'production' ? {
                    collectedAt: Math.floor(Date.now() / 1000), disk: { complete: true, low: [{ mount: '/', percent: 89 }] },
                    failedServices: 2, rebootRequired: true,
                  } : undefined,
                  sections: [
                  { id: 'system', status: 'ok', truncated: false, output: 'PRETTY_NAME="Ubuntu 24.04.1 LTS"\nHostname: ubuntu-server\nKernel: Linux 6.8.0 x86_64 GNU/Linux' },
                ] };
              case 'save_host': {
                if (!args.settings) throw new Error('Missing settings');
                const host = { id: args.id ?? crypto.randomUUID(), settings: args.settings };
                localStorage.setItem('test-hosts', JSON.stringify([...hosts.filter(h => h.id !== host.id), host]));
                return host;
              }
              case 'delete_host': localStorage.setItem('test-hosts', JSON.stringify(hosts.filter(h => h.id !== args.id))); return;
              case 'connect_host':
                if (localStorage.getItem('test-launch-error')) throw new Error('The selected key is unavailable.');
                if (Object.keys(args).sort().join(',') !== 'id,terminal') throw new Error('Unexpected connection arguments');
                return;
              default: throw new Error(`Unexpected native command: ${command}`);
            }
          },
        },
      });
    });
    await page.goto('/hosts');
  });

  test('adds, persists, filters, edits, launches and confirms deletion', async ({ page }, testInfo) => {
    await expect(page.getByRole('heading', { name: 'Set up your first host' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'First host setup guide' })).toHaveAttribute('href', /docs\/first-host\.md$/);
    await page.getByRole('button', { name: 'Check Ansible' }).click();
    await expect(page.getByText('ansible [core 2.19.0]', { exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Add host', exact: true }).click();
    await page.getByRole('textbox', { name: 'Name', exact: true }).fill('Production');
    await page.getByRole('textbox', { name: 'Hostname or IP address' }).fill('server.example.com');
    await page.getByRole('textbox', { name: 'SSH username' }).fill('admin');
    await page.getByRole('combobox', { name: 'Authentication', exact: true }).click();
    await page.getByRole('option', { name: 'Key file in ~/.ssh' }).click();
    await page.getByRole('combobox', { name: 'Key file', exact: true }).click();
    await page.getByRole('option', { name: 'id_ed25519', exact: true }).click();
    await page.getByLabel('Maintenance health check', { exact: true }).selectOption('service');
    await page.getByRole('textbox', { name: 'Service unit', exact: true }).fill('my-app.service');
    await page.getByRole('button', { name: 'Save host', exact: true }).click();
    await expect(page.getByRole('status').first()).toHaveText('Host saved.');
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Production', exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Ping Production' }).click();
    await expect(page.locator('[data-ping-status="successful"]')).toBeVisible();
    await page.getByRole('searchbox', { name: 'Search hosts' }).fill('missing');
    await expect(page.getByRole('heading', { name: 'No matching hosts' })).toBeVisible();
    await page.getByRole('searchbox', { name: 'Search hosts' }).fill('');
    await page.getByRole('button', { name: 'Edit Production', exact: true }).click();
    await expect(page.getByRole('textbox', { name: 'Service unit', exact: true })).toHaveValue('my-app.service');
    await page.getByRole('spinbutton', { name: 'Port' }).fill('2222');
    await page.getByRole('button', { name: 'Save host', exact: true }).click();
    await expect(page.locator('.host-identity .endpoint')).toHaveText('admin@server.example.com');
    await expect(page.locator('.host-port')).toHaveText('Port 2222');
    await page.screenshot({ path: testInfo.outputPath('hosts.png'), fullPage: true });
    await page.getByRole('button', { name: 'Open terminal for Production' }).click();
    await expect(page.getByRole('status')).toContainText('Terminal launched for Production');
    await page.evaluate(() => localStorage.setItem('test-launch-error', '1'));
    await page.getByRole('button', { name: 'Open terminal for Production' }).click();
    await expect(page.getByRole('alert')).toHaveText('The selected key is unavailable.');
    await page.getByRole('button', { name: 'Delete Production', exact: true }).click();
    await page.getByRole('button', { name: 'Keep host', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Production', exact: true })).toBeVisible();
    await page.getByRole('button', { name: 'Delete Production', exact: true }).click();
    await page.getByRole('button', { name: 'Confirm delete', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Set up your first host' })).toBeVisible();
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Set up your first host' })).toBeVisible();
  });

  test('compares selected hosts and exports only the filtered health report', async ({ page }) => {
    await page.evaluate(() => {
      const hosts = [
        { id: 'production', settings: { name: 'Production', address: 'prod.example.net', username: 'admin', port: 22,
          authentication: { kind: 'keyFile', filename: 'id_ed25519' } } },
        { id: 'staging', settings: { name: 'Staging', address: 'stage.example.net', username: 'admin', port: 22,
          authentication: { kind: 'keyFile', filename: 'id_ed25519' } } },
      ];
      localStorage.setItem('test-hosts', JSON.stringify(hosts));
    });
    await page.reload();
    await page.getByRole('checkbox', { name: /Select visible hosts/ }).check();
    await page.getByRole('button', { name: 'Compare selected' }).click();
    const comparison = page.getByRole('table', { name: 'Selected hosts comparison' });
    await expect(comparison.getByRole('row', { name: /Production/ })).toContainText('Ubuntu');
    await expect(comparison.getByRole('row', { name: /Staging/ })).toContainText('Unavailable');
    await page.getByRole('searchbox', { name: 'Search hosts' }).fill('Production');
    await page.getByText('Export filtered health report', { exact: true }).click();
    const downloadPromise = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Download health JSON' }).click();
    const download = await downloadPromise;
    const stream = await download.createReadStream();
    const chunks: Buffer[] = [];
    for await (const chunk of stream) chunks.push(chunk as Buffer);
    const report = Buffer.concat(chunks).toString('utf8');
    expect(JSON.parse(report).hosts.map((host: { name: string }) => host.name)).toEqual(['Production']);
    expect(report).not.toContain('prod.example.net');
    expect(report).not.toContain('id_ed25519');
  });

  test('shows automatic port results without expansion and retains cached results on failure', async ({ page }) => {
    await page.evaluate(() => localStorage.setItem('test-hosts', JSON.stringify([
      { id: 'production', settings: { name: 'Production', address: '192.0.2.10', username: 'admin', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } },
    ])));
    await page.reload();
    const ports = page.locator('[aria-label="Reachable ports for Production"]');
    expect(await page.evaluate(() => localStorage.getItem('test-port-starts'))).toBeNull();
    await expect(ports).toContainText('2 open · 3 filtered');
    await expect(page).toHaveURL(/\/hosts$/);
    await expect(ports.getByRole('list', { name: 'Open ports', exact: true })).toBeVisible();
    await expect(ports.getByRole('list', { name: 'Filtered ports', exact: true })).toBeVisible();
    await expect(ports.getByRole('list', { name: 'Open ports', exact: true })).toContainText('443 · https');
    await expect(ports.getByRole('list', { name: 'Filtered ports', exact: true })).toHaveText('80–82');
    await expect(ports).not.toContainText('Closed:');
    await expect(ports).not.toContainText('Ansible logs');
    await expect(ports.locator('pre')).toHaveCount(0);
    await ports.getByRole('button', { name: 'Scan all TCP ports (up to 10 min)', exact: true }).click();
    await expect(ports).toContainText('Full TCP');
    await page.evaluate(() => localStorage.setItem('test-port-error', 'yes'));
    await page.getByRole('button', { name: 'Scan ports for Production', exact: true }).click();
    await expect(ports).toContainText('Last successful scan');
    await expect(ports).toContainText('2 open · 3 filtered');
    await expect(ports.getByRole('alert')).toContainText('Install Nmap on this computer');
    await page.setViewportSize({ width: 390, height: 844 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  });

  test('filters hosts by attention, retains stale findings, and opens targeted review without dispatch', async ({ page }) => {
    await page.evaluate(() => {
      localStorage.setItem('test-fleet-health', 'yes');
      localStorage.setItem('test-hosts', JSON.stringify(['production', 'staging'].map((id, i) => ({
        id, settings: { name: i ? 'Staging' : 'Production', address: '192.0.2.' + (10 + i),
          username: 'admin', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } },
      }))));
    });
    await page.reload();
    const health = page.locator('[aria-label="Health for Production"]');
    await expect(health.getByRole('link', { name: 'Disk space low · / 89%' })).toHaveAttribute('href', '/hosts/production?tab=storage');
    await expect(health.getByRole('link', { name: 'Failed services · 2' })).toHaveAttribute('href', '/hosts/production?tab=services');
    await expect(page.locator('[aria-label="Health for Staging"]')).toContainText('Health unknown');
    await page.getByRole('checkbox', { name: /^Select Staging/ }).check();
    await page.getByRole('button', { name: 'Needs attention (1)' }).click();
    await expect(page.getByText('1 hidden by filters', { exact: false })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Staging', exact: true })).toHaveCount(0);
    await page.getByRole('button', { name: 'Cards', exact: true }).click();
    await expect(health.getByRole('link', { name: 'Reboot required' })).toBeVisible();
    await page.evaluate(() => localStorage.setItem('test-os-error', 'yes'));
    await page.getByRole('button', { name: 'Refresh', exact: true }).click();
    await expect(health).toContainText('Stale · last checked');
    await expect(health).toContainText('Disk space low');
    await health.getByRole('link', { name: 'Reboot required' }).click();
    await expect(page).toHaveURL(/automation\/reboot\?host=production$/);
    await expect(page.getByRole('list', { name: 'Selected hosts' })).toHaveText('Production');
    await expect(page.getByRole('button', { name: 'Review reboot', exact: true })).toBeEnabled();
    expect(await page.evaluate(() => sessionStorage.getItem('test-reboot-dispatch'))).toBeNull();
    await page.goBack();
    await expect(page.getByText('1 hidden by filters', { exact: false })).toBeVisible();
    await page.getByRole('button', { name: 'Needs attention (1)' }).press('Enter');
    await expect(page.getByRole('checkbox', { name: /^Select Staging/ })).toBeChecked();
  });

  test('changes the hostname inline with keyboard save and cancel', async ({ page }) => {
    await page.evaluate(() => localStorage.setItem('test-hosts', JSON.stringify([
      { id: 'production', settings: { name: 'Production', address: '192.0.2.10', username: 'admin', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } },
    ])));
    await page.reload();
    await expect(page.getByRole('button', { name: 'Copy hostname for Production' })).toHaveText('ubuntu-server');
    await page.getByRole('button', { name: 'Change hostname for Production' }).click();
    const input = page.getByRole('textbox', { name: 'System hostname', exact: true });
    await expect(input).toBeFocused();
    await input.fill('cancel-me'); await input.press('Escape');
    await expect(input).toHaveCount(0);
    await page.getByRole('button', { name: 'Change hostname for Production' }).click();
    await input.fill('web-01'); await input.press('Enter');
    await expect(page.getByRole('button', { name: 'Copy hostname for Production' })).toHaveText('web-01');
    await expect(page.getByText('Hostname changed to web-01.', { exact: true })).toBeVisible();
    await expect(page).toHaveURL(/\/hosts$/);
    await expect(page.locator('.endpoint')).toHaveText('admin@192.0.2.10');
    await page.getByText('Ansible logs', { exact: true }).click();
    await expect(page.getByText('ansible.builtin.hostname SUCCESS', { exact: true })).toBeVisible();
  });

  test('shows quick info and icon shortcuts in cards and a responsive list', async ({ page, browserName }, testInfo) => {
    await page.evaluate(() => localStorage.setItem('test-hosts', JSON.stringify([
      { id: 'production', settings: { name: 'Production', address: 'server.example.com', username: 'admin', port: 2222, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } },
      { id: 'staging', settings: { name: 'Staging', address: 'staging.example.com', username: 'deploy', port: 22, authentication: { kind: 'agent', fingerprint: 'SHA256:example-agent-fingerprint' } } },
      { id: 'database', settings: { name: 'Database', address: '2001:db8::42', username: 'postgres', port: 22, authentication: { kind: 'keyFile', filename: 'database_ed25519' } } },
    ])));
    await page.reload();
    const inventory = page.getByRole('list', { name: 'Saved hosts' });
    await expect(page.getByRole('button', { name: 'List', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('button', { name: 'Cards', exact: true }).click();
    await expect(inventory.locator(':scope > li')).toHaveCount(3);
    const production = inventory.locator(':scope > li').filter({ has: page.getByRole('heading', { name: 'Production', exact: true }) });
    await expect(production.locator('.os-summary')).toContainText('Ubuntu 24.04.1 LTS');
    await page.evaluate(() => localStorage.setItem('test-os-error', 'yes'));
    await page.getByRole('button', { name: 'Refresh', exact: true }).click();
    await expect(production.locator('.os-summary')).toHaveAttribute('aria-busy', 'false');
    await expect(production.locator('.os-summary')).toContainText('Ubuntu 24.04.1 LTS');
    await expect(production.locator('.os-summary')).toHaveAccessibleDescription(/Last known OS/);
    await page.evaluate(() => localStorage.removeItem('test-os-error'));
    await page.getByRole('button', { name: 'Refresh', exact: true }).click();

    if (browserName === 'chromium') {
      await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
      await production.getByRole('button', { name: 'Copy address for Production', exact: true }).click();
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('server.example.com');
      await expect(page.getByText('Address copied for Production.', { exact: true })).toBeVisible();
      await production.getByRole('button', { name: 'Copy port for Production', exact: true }).focus();
      await page.keyboard.press('Enter');
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('2222');
    }
    await expect(inventory.locator(':scope > li').filter({ has: page.getByRole('heading', { name: 'Staging', exact: true }) }).locator('.os-summary')).toContainText('OS not yet detected');
    const infoToggle = production.getByRole('button', { name: 'Quick info for Production', exact: true });
    const positionInHost = () => infoToggle.evaluate(element => {
      const rect = element.getBoundingClientRect();
      const row = element.closest('li')!.getBoundingClientRect();
      return { x: rect.left - row.left, y: rect.top - row.top };
    });
    const collapsedPosition = await positionInHost();
    await infoToggle.click();
    const expandedPosition = await positionInHost();
    expect(expandedPosition?.x).toBe(collapsedPosition?.x);
    expect(expandedPosition?.y).toBe(collapsedPosition?.y);
    await expect(production.getByText('Linux 6.8.0 x86_64 GNU/Linux', { exact: true })).toBeVisible();
    if (browserName === 'chromium') {
      await production.getByRole('button', { name: 'Copy kernel for Production', exact: true }).click();
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('Linux 6.8.0 x86_64 GNU/Linux');
      await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
    }
    await expect(production.getByText('~/.ssh/id_ed25519', { exact: true })).toBeVisible();
    for (const [label, tab] of [['Overview', 'system'], ['Services', 'services'], ['Processes', 'processes'], ['Accounts', 'accounts']]) {
      await expect(production.getByRole('link', { name: `${label} for Production` })).toHaveAttribute('href', `/hosts/production?tab=${tab}`);
    }
    await page.screenshot({ path: testInfo.outputPath('inventory-cards.png'), fullPage: true });
    await page.getByRole('button', { name: 'List', exact: true }).click();
    await expect(inventory).not.toHaveClass(/card-view/);
    await expect(production.getByText('~/.ssh/id_ed25519', { exact: true })).toBeVisible();
    await page.setViewportSize({ width: 390, height: 844 });
    await page.getByText("Inventory columns", { exact: true }).click();
    for (const name of ["Kernel", "Uptime", "Tags"]) await page.getByRole("checkbox", { name, exact: true }).check();
    await expect(production.getByText(/Uptime at last check/)).toBeVisible();
    await production.getByRole('button', { name: 'Open terminal for Production' }).scrollIntoViewIfNeeded();
    await expect(production.getByRole('button', { name: 'Open terminal for Production' })).toBeInViewport();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath('inventory-mobile.png'), fullPage: true });
    await production.getByRole('button', { name: 'Open terminal for Production' }).click();
    await expect(page.getByRole('status')).toContainText('Terminal launched for Production');
  });
});
