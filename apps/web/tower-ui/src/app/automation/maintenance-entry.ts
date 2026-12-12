export interface MaintenanceEntry {
  id: string;
  action: 'packages' | 'reboot' | 'release-upgrade' | 'ping' | 'hostname';
  state: string;
  archived?: boolean;
  snapshot?: {
    name: string;
    address: string;
    port: number;
    approvedAt: number | null;
    kernel: boolean;
  } | null;
  archivedAt: number | null;
}

export const MAINTENANCE_ACTIONS = {
  packages: 'Package updates',
  reboot: 'Reboot',
  'release-upgrade': 'Release upgrade',
  ping: 'Ping',
  hostname: 'Hostname change',
};
