import { expect, test } from '@playwright/test';

test('explores primary and supplementary memberships and reviews contextual changes', async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    const host = { id: 'accounts-host', settings: { name: 'Debian server', username: 'admin', address: 'server.example.com', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } };
    const sections = [
      { id: 'users', status: 'ok', truncated: false, output: 'root:0:0:Root:/root:/bin/bash\nalice:1000:1000:Alice Smith:/home/alice:/bin/bash\nworker:101:1001:Service account:/srv/worker:/usr/sbin/nologin' },
      { id: 'groups', status: 'ok', truncated: false, output: 'root:0:\nalice:1000:\nops:1001:alice,external\naudit:1002:' },
    ];
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args: { action?: unknown }) => {
      if (command === 'list_hosts') return [host];
      if (command === 'list_terminals') return [{ id: 'xterm', label: 'xterm' }];
      if (command === 'inspect_host') return { supported: true, elevated: false, collectedAt: 1789800000, sections };
      if (command === 'review_host_action') {
        sessionStorage.setItem('reviewed-account-action', JSON.stringify(args.action));
        return { id: 'review', host, summary: 'Membership change', command: 'Reviewed membership command', warning: 'Changes supplementary membership', expiresAt: 9999999999 };
      }
      sessionStorage.setItem('unexpected-account-command', command);
      throw new Error('Unexpected native command');
    } } });
  });
  await page.goto('/hosts/accounts-host');
  await page.getByRole('button', { name: 'Users & groups', exact: true }).click();
  const view = page.getByRole('region', { name: 'Users and groups explorer', exact: true });
  await expect(view.getByRole('table', { name: 'Users', exact: true }).locator('tbody tr')).toHaveCount(3);
  await view.getByRole('searchbox', { name: 'Search users', exact: true }).fill('ops');
  await expect(view.getByRole('table').locator('tbody tr')).toHaveCount(2);
  await view.getByRole('table').getByRole('button', { name: 'alice', exact: true }).click();
  const user = view.getByRole('complementary', { name: 'User details' });
  await expect(user.getByRole('heading', { name: 'Primary group · GID 1000' })).toBeVisible();
  await expect(user.getByRole('heading', { name: 'Supplementary groups · 1' })).toBeVisible();
  await expect(user.getByRole('button', { name: 'Review removing alice from alice', exact: true })).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('account-memberships.png'), fullPage: true });
  await user.getByRole('combobox', { name: 'Add to supplementary group' }).selectOption('audit');
  await user.getByRole('button', { name: 'Review addition', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Review: Membership change' })).toBeFocused();
  expect(JSON.parse(await page.evaluate(() => sessionStorage.getItem('reviewed-account-action')) ?? '{}')).toEqual({ kind: 'membership', username: 'alice', group: 'audit', add: true });
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await user.getByRole('button', { name: 'ops', exact: true }).click();
  const group = view.getByRole('complementary', { name: 'Group details' });
  await expect(group.getByRole('heading', { name: 'Primary members · 1' })).toBeVisible();
  await expect(group.getByText('external · account not captured', { exact: true })).toBeVisible();
  await expect(group.getByRole('button', { name: 'Review removing external from ops' })).toBeDisabled();
  await group.getByRole('button', { name: 'worker', exact: true }).click();
  await expect(user.getByText('/usr/sbin/nologin', { exact: true })).toBeVisible();
  await view.getByRole('button', { name: 'Close details', exact: true }).click();
  await view.getByRole('button', { name: 'Groups (4)', exact: true }).click();
  await view.getByRole('combobox', { name: 'Show', exact: true }).selectOption('empty');
  await expect(view.getByRole('table').locator('tbody tr')).toHaveCount(1);
  await expect(view.getByRole('table').getByRole('button', { name: 'audit', exact: true })).toBeVisible();
  await page.setViewportSize({ width: 540, height: 820 });
  await view.scrollIntoViewIfNeeded();
  await page.screenshot({ path: testInfo.outputPath('accounts-narrow.png'), fullPage: true });
  expect(await page.evaluate(() => sessionStorage.getItem('unexpected-account-command'))).toBeNull();
});


test('creates, edits and deletes local users and groups through reviewed Ansible actions without a terminal', async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    type Action = { kind: string; username?: string; group?: string; uid?: number; gid?: number; description?: string; shell?: string; add?: boolean };
    const host = { id: 'manage', settings: { name: 'Ubuntu server', username: 'admin', address: '192.0.2.1', port: 22, authentication: { kind: 'keyFile', filename: 'id_ed25519' } } };
    let users = ['root:0:0:Root:/root:/bin/bash', 'admin:1000:1000:Admin:/home/admin:/bin/bash'];
    let groups = ['root:0:', 'admin:1000:'];
    let action: Action;
    let sequence = 0;
    const snapshot = () => ({ supported: true, elevated: false, collectedAt: 100, sections: [
      { id: 'system', status: 'ok', truncated: false, output: 'ID=ubuntu\nPRETTY_NAME="Ubuntu Server"' },
      { id: 'users', status: 'ok', truncated: false, output: users.join('\n') },
      { id: 'groups', status: 'ok', truncated: false, output: groups.join('\n') },
    ] });
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args: { action?: Action } = {}) => {
      if (command === 'list_hosts') return [host];
      if (command === 'list_terminals') return [];
      if (command === 'inspect_host') return snapshot();
      if (command === 'review_host_action') {
        action = args.action!; sequence++;
        sessionStorage.setItem('last-account-action', JSON.stringify(action));
        return { id: String(sequence), host, summary: action.kind + ' ' + (action.username ?? action.group), command: 'ansible.builtin.user / ansible.builtin.group', warning: 'Home directory and files are retained on deletion.', expiresAt: 9999999999 };
      }
      if (command === 'start_host_action') {
        const calls = Number(sessionStorage.getItem('account-starts') ?? '0') + 1;
        sessionStorage.setItem('account-starts', String(calls));
        if (sessionStorage.getItem('fail-account-action')) return { id: String(sequence), hostId: host.id, state: 'unknown', message: 'Connection lost. Refresh before retrying.', overview: null };
        if (action.kind === 'createUser') { users.push(action.username + ':1001:1001::/home/' + action.username + ':/bin/bash'); groups.push(action.username + ':1001:'); }
        if (action.kind === 'createGroup') groups.push(action.group + ':2000:');
        if (action.kind === 'updateUser') users = users.map(line => line.startsWith(action.username + ':') ? [action.username, action.uid, groups.find(g => g.startsWith(action.group + ':'))!.split(':')[1], action.description, '/home/' + action.username, action.shell].join(':') : line);
        if (action.kind === 'membership') groups = groups.map(line => {
          const [name, gid, members] = line.split(':');
          if (name !== action.group) return line;
          const next = members.split(',').filter(member => member && member !== action.username);
          if (action.add) next.push(action.username!);
          return [name, gid, next.join(',')].join(':');
        });
        if (action.kind === 'deleteUser') users = users.filter(line => !line.startsWith(action.username + ':'));
        if (action.kind === 'deleteGroup') groups = groups.filter(line => !line.startsWith(action.group + ':'));
        return { id: String(sequence), hostId: host.id, state: 'succeeded', message: 'Change completed and verified.', logs: 'ansible.builtin.user SUCCESS', overview: { ...snapshot(), sections: snapshot().sections.filter(section => section.id !== 'system') } };
      }
      throw new Error('Unexpected command: ' + command);
    } } });
  });
  await page.goto('/hosts/manage?tab=accounts');
  const view = page.getByRole('region', { name: 'Users and groups explorer', exact: true });
  await view.getByRole('table', { name: 'Users', exact: true }).getByRole('button', { name: 'root', exact: true }).click();
  await expect(view.getByRole('button', { name: 'Delete user', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'New user', exact: true }).click();
  await page.getByRole('textbox', { name: 'New username', exact: true }).fill('alice');
  await page.getByRole('button', { name: 'Review user creation', exact: true }).click();
  await expect(page.getByRole('dialog')).toContainText('Ansible verifies');
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  const userTable = view.getByRole('table', { name: 'Users', exact: true });
  await expect(userTable.getByRole('button', { name: 'alice', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'New group', exact: true }).click();
  await page.getByRole('textbox', { name: 'New group name', exact: true }).fill('ops');
  await page.getByRole('button', { name: 'Review group creation', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await userTable.getByRole('button', { name: 'alice', exact: true }).click();
  const user = view.getByRole('complementary', { name: 'User details', exact: true });
  await user.getByRole('button', { name: 'Edit user', exact: true }).click();
  await user.getByRole('textbox', { name: 'Description', exact: true }).fill('Operations');
  await user.getByRole('combobox', { name: 'Login shell', exact: true }).fill('/bin/sh');
  await user.getByRole('button', { name: 'Review user changes', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(user.locator('dd').filter({ hasText: 'Operations' })).toBeVisible();
  await user.getByRole('button', { name: 'Cancel editing', exact: true }).click();
  await user.getByRole('combobox', { name: 'Add to supplementary group' }).selectOption('ops');
  await user.getByRole('button', { name: 'Review addition', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(user.getByRole('heading', { name: 'Supplementary groups · 1' })).toBeVisible();
  await user.getByRole('button', { name: 'Review removing alice from ops', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(user.getByRole('heading', { name: 'Supplementary groups · 0' })).toBeVisible();
  await user.getByRole('button', { name: 'Delete user', exact: true }).click();
  await expect(page.getByRole('dialog')).toContainText('Home directory and files are retained');
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(userTable.getByRole('button', { name: 'alice', exact: true })).toBeVisible();
  await user.getByRole('button', { name: 'Delete user', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(userTable.getByRole('button', { name: 'alice', exact: true })).toHaveCount(0);
  await view.getByRole('button', { name: 'Groups (4)', exact: true }).click();
  const groupTable = view.getByRole('table', { name: 'Groups', exact: true });
  await groupTable.getByRole('button', { name: 'ops', exact: true }).click();
  await view.getByRole('button', { name: 'Delete group', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(groupTable.getByRole('button', { name: 'ops', exact: true })).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath('managed-accounts.png'), fullPage: true });
  await groupTable.getByRole('button', { name: 'alice', exact: true }).click();
  await page.evaluate(() => sessionStorage.setItem('fail-account-action', 'yes'));
  await view.getByRole('button', { name: 'Delete group', exact: true }).click();
  await page.getByRole('button', { name: 'Confirm change', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Connection lost' })).toBeVisible();
  await expect(groupTable.getByRole('button', { name: 'alice', exact: true })).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.getItem('account-starts'))).toBe('8');
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
