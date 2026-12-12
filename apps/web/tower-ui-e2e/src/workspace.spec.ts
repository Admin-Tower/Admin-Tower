import { inventoryBatch } from './inventory-batch';
import { expect, test } from '@playwright/test';

test.beforeEach(async ({ page }) => inventoryBatch(page));

test('keeps context, reviews row actions in place and switches hosts directly', async ({ page }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.addInitScript(() => {
    const hosts = ['Alpha', 'Beta'].map(name => ({ id: name.toLowerCase(), settings: { name, address: name.toLowerCase() + '.example.com', username: 'admin', port: 22, authentication: { kind: 'agent', fingerprint: 'SHA256:fixture' } } }));
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args: Record<string, unknown> = {}) => {
      if (command === 'list_hosts') return hosts;
      if (command === 'list_terminals') return [{ id: 'xterm', label: 'xterm' }];
      if (command === 'inspect_host' || command === 'host_system_info') return { collectedAt: Date.now() / 1000, supported: true, elevated: false, sections: [
        { id: 'system', status: 'ok', truncated: false, output: 'PRETTY_NAME="Debian GNU/Linux"' },
        { id: 'services', status: 'ok', truncated: false, output: 'ssh.service loaded active running OpenSSH\ncron.service loaded active running Scheduled tasks\nworker.service loaded failed failed Worker' },
      ] };
      if (command === 'review_host_action') {
        const action = args['action'] as { verb: string; unit: string };
        return { id: 'review', host: hosts.find(h => h.id === args['id']), summary: action.verb + ' ' + action.unit, command: 'systemctl ' + action.verb + ' -- ' + action.unit, warning: 'The service will restart.', expiresAt: Date.now() / 1000 + 300 };
      }
      if (command === 'start_host_action') { sessionStorage.setItem('executed', 'yes'); throw new Error('This test must not execute actions'); }
      throw new Error('Unexpected command ' + command);
    } } });
  });
  await page.goto('/hosts/alpha?tab=services');
  const search = page.getByRole('searchbox', { name: 'Search Loaded services', exact: true });
  await search.fill('ssh');
  const restart = page.getByRole('button', { name: 'Restart ssh.service', exact: true });
  await restart.click();
  const dialog = page.getByRole('dialog', { name: 'Review: restart ssh.service' });
  await expect(dialog).toBeVisible();
  await expect(page.locator('#review-heading')).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath('service-review.png') });
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(restart).toBeFocused();
  expect(await page.evaluate(() => sessionStorage.getItem('executed'))).toBeNull();
  await page.getByRole('button', { name: 'Overview', exact: true }).click();
  await page.goBack();
  await expect(search).toHaveValue('ssh');
  await expect(page.getByRole('table', { name: 'Loaded services', exact: true }).locator('tbody tr')).toHaveCount(1);
  await page.getByRole('button', { name: 'Services', exact: true }).focus();
  await page.keyboard.press('/');
  await expect(search).toBeFocused();
  await page.getByRole('combobox', { name: 'Switch host', exact: true }).selectOption('beta');
  await expect(page.getByRole('heading', { name: 'Beta', exact: true })).toBeVisible();
  await expect(search).toHaveValue('');
  await expect(page.getByRole('button', { name: 'Services', exact: true })).toHaveAttribute('aria-current', 'page');
  await page.screenshot({ path: testInfo.outputPath('services-workspace.png') });
  await page.setViewportSize({ width: 540, height: 820 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.screenshot({ path: testInfo.outputPath('services-workspace-narrow.png') });
  expect(errors).toEqual([]);
});

test('searches typed workspace records with the keyboard and opens the exact run', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.addInitScript(() => {
    const host = { id: 'alpha', settings: { name: 'Alpha', address: 'alpha.example.com', username: 'admin', port: 22,
      authentication: { kind: 'agent', fingerprint: 'SHA256:fixture' } } };
    const release = { id: '7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568', action: 'release-upgrade', state: 'restored', archivedAt: 1, archived: true,
      snapshot: { name: 'Previous name', address: 'original.example.com', port: 2222, approvedAt: 1, kernel: false } };
    const newer = { id: 'later-upgrade', action: 'release-upgrade', state: 'running', archivedAt: 3 };
    const reboot = { id: 'example-reboot', action: 'reboot', state: 'successful', archivedAt: 2 };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string) => {
      if (/^(apply_|start_)/.test(command)) sessionStorage.setItem('dispatchedWorkspaceAction', command);
      if (command === 'list_hosts') return [host];
      if (command === 'list_host_groups') return [{ id: 'linux', name: 'Linux', memberIds: ['alpha'] }];
      if (command === 'search_maintenance_history') return { alpha: [release, reboot] };
      if (command === 'maintenance_history') return [newer, release, reboot];
      if (command === 'inspect_host' || command === 'host_system_info') return {
        collectedAt: 2, supported: true, elevated: false, sections: [
          { id: 'system', status: 'ok', truncated: false, output: 'PRETTY_NAME="Debian GNU/Linux"' },
        ],
      };
      return [];
    } } });
  });
  await page.goto('/hosts');
  const opener = page.getByRole('button', { name: 'Search', exact: true });
  await opener.focus();
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Search workspace' });
  const input = palette.getByRole('searchbox');
  await expect(input).toBeFocused();
  await expect(palette.getByRole('button', { name: /Group Linux/ })).toBeVisible();
  await input.pressSequentially('group linux');
  await expect(palette.getByRole('button', { name: /Task Ping/ })).toHaveCount(0);
  await expect(palette.getByRole('button', { name: /Group Linux/ })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(opener).toBeFocused();
  await opener.click();
  await expect(palette.getByRole('button', { name: /Group Linux/ })).toBeVisible();
  await input.pressSequentially('run 7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568');
  const match = palette.getByRole('button', { name: /Run Release upgrade Alpha/ });
  await expect(match).toBeVisible();
  await input.press('ArrowDown');
  await expect(match).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/\/hosts\/alpha\?run=7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568$/);
  await expect(page.getByText('Run 7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568')).toBeVisible();
  await expect(page.getByText('Run example-reboot')).toHaveCount(0);
  await page.reload();
  await expect(page.getByText('Previous name · original.example.com:2222')).toBeVisible();
  await expect(page.getByText('Archived run')).toBeVisible();
  const downloading = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download redacted recovery evidence' }).click();
  const file = await downloading;
  expect(file.suggestedFilename()).toBe('recovery-7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568.json');
  const bytes = await (await file.createReadStream()).toArray();
  const text = Buffer.concat(bytes).toString();
  expect(JSON.parse(text)).toMatchObject({ runId: '7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568', state: 'restored' });
  expect(text).not.toContain('original.example.com');
  await expect(page.getByText('Run later-upgrade')).toHaveCount(0);
  await expect(page.getByText('View latest Release upgrade')).toHaveCount(0);
  await page.getByText('Show all host operations').click();
  await page.getByRole('listitem').filter({ hasText: 'Run later-upgrade' }).getByRole('link', { name: 'Release upgrade', exact: true }).click();
  await expect(page.getByText('Run later-upgrade')).toBeVisible();
  await expect(page.getByText('Run 7cfdaf4a-8a0a-4b9a-8ab1-e3c2efb87568')).toHaveCount(0);
  expect(await page.evaluate(() => sessionStorage.getItem('dispatchedWorkspaceAction'))).toBeNull();
  expect(errors).toEqual([]);
});

test('maintenance notifications are opt-in and open the reported run', async ({ page }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    const host = { id: 'alpha', settings: { name: 'Alpha', address: 'alpha.example.com', username: 'admin', port: 22,
      authentication: { kind: 'agent', fingerprint: 'SHA256:fixture' } } };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args: unknown) => {
      if (command === 'list_hosts') return [host];
      if (command === 'latest_ping' || command === 'latest_reboots' || command === 'latest_release_upgrade') return null;
      if (command === 'latest_packages') {
        return { id: 'fixture-packages', targetLabel: 'Alpha', phase: 'finished', active: false, results: [
          { host, state: sessionStorage.getItem('package-state') ?? 'running', plan: null, rebootRequired: false },
        ] };
      }
      if (command === 'notify_maintenance') {
        sessionStorage.setItem('notification', JSON.stringify(args));
        return true;
      }
      return [];
    } } });
  });
  await page.goto('/hosts');
  const preference = page.getByRole('checkbox', { name: 'Maintenance notifications' });
  await expect(preference).not.toBeChecked();
  await page.clock.fastForward(7000);
  expect(await page.evaluate(() => sessionStorage.getItem('notification'))).toBeNull();
  await preference.check();
  await expect(preference).toBeChecked();
  await page.evaluate(() => sessionStorage.setItem('package-state', 'successful'));
  await page.clock.fastForward(7000);
  await expect(page).toHaveURL(/\/automation\/packages\?host=alpha$/);
  expect(await page.evaluate(() => JSON.parse(sessionStorage.getItem('notification') ?? '{}')))
    .toEqual({ action: 'packages', outcome: 'completed' });
});

test('shows saved OS, hostname and observation time before a fresh probe returns', async ({ page }) => {
  await page.addInitScript(() => {
    const host = { id: 'alpha', settings: { name: 'Alpha', address: 'alpha.example.invalid', username: 'admin',
      port: 22, authentication: { kind: 'keyFile', filename: 'fixture' } } };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { withFacts?: boolean }) => {
      if (command === 'list_hosts') return [args?.withFacts ? { ...host, facts: {
        updatedAt: 1700000000000, name: 'Ubuntu cached', hostname: 'alpha.example', kernel: 'Linux 6.8',
      } } : host];
      if (command === 'host_system_info') return new Promise(() => undefined);
      if (command === 'list_identities') return { agentIdentities: [], keyFiles: [] };
      if (command.startsWith('latest_')) return null;
      return [];
    } } });
  });
  await page.goto('/hosts');
  await expect(page.locator('.os-summary')).toContainText('Ubuntu cached');
  await expect(page.getByText('alpha.example', { exact: true })).toBeVisible();
  await expect(page.locator('time[datetime^="2023-11-"]')).toBeVisible();
  await expect(page.getByText('Refreshing', { exact: false }).first()).toBeVisible();
});

test('opens the exact host run from saved notifications and filtered history', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('admin-tower.maintenance-notifications.v1.history', JSON.stringify([
      { action: 'packages', outcome: 'completed', run: 'old-run', host: 'alpha', at: 172800000 },
    ]));
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string) => {
      if (command === 'list_hosts') return [{ id: 'alpha', settings: { name: 'Alpha', address: 'alpha.invalid', port: 22, username: 'admin', authentication: { kind: 'agent' } } }];
      if (command === 'search_maintenance_history') return { alpha: [
        { action: 'packages', state: 'successful', id: 'old-run', archivedAt: 172800 },
        { action: 'reboot', state: 'failed', id: 'other', archivedAt: 86400 },
      ] };
      return [];
    } } });
  });
  await page.goto('/automation');
  await page.getByText('Run history', { exact: true }).click();
  await page.getByLabel('Host or run ID').fill('Alpha');
  await page.getByLabel('Date (UTC)').fill('1970-01-03');
  await expect(page.getByText('1 matching host records')).toBeVisible();
  await expect(page.getByRole('link', { name: /old-run/ })).toHaveAttribute('href', '/hosts/alpha?run=old-run');
  await page.getByRole('button', { name: 'Notifications', exact: true }).click();
  await page.getByRole('dialog').getByRole('link', { name: /old-run/ }).click();
  await expect(page).toHaveURL(/\/hosts\/alpha\?run=old-run$/);
});
