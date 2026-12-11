export interface MaintenanceEntry {
  id: string;
  action: 'packages' | 'reboot' | 'release-upgrade' | 'ping' | 'hostname';
  state: string;
  archivedAt: number | null;
}

export const MAINTENANCE_ACTIONS = {
  packages: 'Package updates',
  reboot: 'Reboot',
  'release-upgrade': 'Release upgrade',
  ping: 'Ping',
  hostname: 'Hostname change',
};
