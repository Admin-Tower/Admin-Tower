import { InventorySelection } from '../hosts/inventory-selection.service';
import { Host } from '../hosts/hosts.service';
import { targetDrift } from './target-drift';

const host = (id: string, name: string): Host => ({ id, settings: {
  name, username: 'admin', address: '192.0.2.1', port: 22, authentication: { kind: 'agent', fingerprint: 'private' },
} });

it('compares named groups across reload, including removed members, using stable host IDs', () => {
  let saved = '';
  vi.stubGlobal('localStorage', { getItem: () => saved, setItem: (_: string, value: string) => { saved = value; } });
  try {
    const selection = new InventorySelection();
    selection.hosts.set([host('1', 'A'), host('2', 'B')]);
    selection.groups.set([{ id: 'ops', name: 'Ops', memberIds: ['1', '2'] }]);
    selection.selectGroup('ops', true);
    selection.saveSelection('Weekly');
    expect(saved).not.toContain('private');
    const restored = new InventorySelection();
    restored.hosts.set([host('2', 'Renamed'), host('3', 'C')]);
    restored.groups.set([{ id: 'ops', name: 'Ops', memberIds: ['2', '3'] }]);
    restored.restoreSelection('Weekly');
    expect(targetDrift(restored.baseline()?.members ?? [], restored.selectedHosts())).toEqual({
      added: [{ id: '3', name: 'C' }], missing: [{ id: '1', name: 'A' }],
    });
    restored.clear();
    expect(restored.baseline()).toBeUndefined();
  } finally { vi.unstubAllGlobals(); }
});
