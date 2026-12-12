import { Injectable, signal } from '@angular/core';
import { Channel, invoke, isTauri } from '@tauri-apps/api/core';

export type Authentication =
  | { kind: 'agent'; fingerprint: string }
  | { kind: 'keyFile'; filename: string };

export type MaintenanceCheck = { kind: 'http' | 'service'; target: string };
export interface JumpHost { address: string; username: string; port: number; authentication: Authentication }

export interface HostInput {
  name: string;
  address: string;
  username: string;
  port: number;
  authentication: Authentication;
  tags?: string[];
  maintenanceNote?: string;
  maintenanceExclusion?: string;
  consoleUrl?: string;
  jumpHost?: JumpHost;
  maintenanceCheck?: MaintenanceCheck;
}
export interface TrustReview { address: string; port: number; keys: { algorithm: string; fingerprint: string; kind: "host" | "revoked" | "authority" }[] }
export interface Host { id: string; settings: HostInput }
export interface InventoryImportRow { row: number; name: string | null; status: 'accepted' | 'duplicate' | 'invalid'; detail: string }
export interface InventoryRestorePreview { addedHosts: string[]; addedGroups: string[]; conflicts: string[]; revision: string }
export interface IdentityOptions {
  agentIdentities: { fingerprint: string; algorithm: string }[];
  keyFiles: string[];
  agentError: string | null;
  keyError: string | null;
}
export interface HtopFrame { data: string; ended: boolean; message: string }
export interface Terminal { id: string; label: string }

export type HostAction =
  | { kind: 'setHostname'; hostname: string }
  | { kind: 'createUser'; username: string }
  | { kind: 'createGroup'; group: string }
  | { kind: 'updateUser'; username: string; uid: number; description: string; shell: string; group: string }
  | { kind: 'deleteUser'; username: string; uid: number }
  | { kind: 'setPasswordLock'; username: string; uid: number; locked: boolean }
  | { kind: 'authorizedKey'; username: string; uid: number; key: string; add: boolean }
  | { kind: 'deleteGroup'; group: string; gid: number }
  | { kind: 'membership'; username: string; group: string; add: boolean }
  | { kind: 'service'; unit: string; verb: 'start' | 'stop' | 'restart' | 'reload' | 'enable' | 'disable' }
  | { kind: 'inspect'; elevated: boolean };
export interface HostSection { id: string; status: string; output: string; truncated: boolean }
export interface HostCapabilities { distro: string; version?: string; inspect: boolean; accounts: boolean; services: boolean; packageUpdates: boolean; reboot: boolean; releaseUpgrade: boolean }
export interface HostOverview { target?: Host | null; collectedAt: number; elevated: boolean; supported: boolean; capabilities?: HostCapabilities; sections: HostSection[] }
export type EvidenceKind = 'sudo' | 'service' | 'failure' | 'storage' | 'kernel-preview' | 'workloads' | 'certificate' | 'clock' | 'repositories' | 'disk-health';
export interface HostEvidence { remoteMillis?: number; label: string; available: boolean; text: string }
export interface ActionReview { id: string; host: Host; summary: string; command: string; warning: string; expiresAt: number; changes?: { field: string; before: string | null; after: string | null }[]; serviceImpact?: HostEvidence[] }
export interface HostOperation { id: string; hostId: string; state: string; message: string; overview: HostOverview | null; logs?: string }

export interface FleetHealth {
  collectedAt: number;
  disk: { complete: boolean; low: { mount: string; percent: number }[] };
  failedServices: number | null;
  rebootRequired: boolean | null;
}

export interface KernelInventory { running: string; installed: [string, string][]; candidates: [string, string][]; collectedAt: number }
type Observation = { id: string; result: { Ok: InventorySystemResponse } | { Err: string } };
type Pending = { id: string; resolve(value: InventorySystemResponse): void; reject(error: unknown): void };
type InventorySystemResponse = Pick<HostOverview, 'target' | 'collectedAt' | 'sections'> & { health?: FleetHealth; kernelInventory?: KernelInventory };

export function connectionKey({ settings }: Host) {
  const { address, port, username, authentication, jumpHost } = settings;
  return JSON.stringify([address, port, username, authentication.kind,
    authentication.kind === 'agent' ? authentication.fingerprint : authentication.filename, jumpHost]);
}

export interface HostSystemInfo {
  name: string; hostname: string; kernel: string; pending: boolean; error: string;
  settings: string; updatedAt: number;
  uptimeSeconds?: number;
  health?: FleetHealth;
  kernelInventory?: KernelInventory;
}

export interface PortSnapshot {
  ports: { port: number; service: string }[];
  filteredPorts: string[];
  counts: Record<string, number>; total: number; truncated: boolean;
  address: string; origin: string; sourceAddress: string;
  scope: 'common' | 'full'; selection: string; scannedAt: number;
}
export interface PortScanRun {
  id: string; hostId: string; address: string; sshPort: number;
  active: boolean; scope: 'common' | 'full'; error: string; logs: string;
  snapshot: PortSnapshot | null;
  startedAt?: number; completedAt?: number;
}

@Injectable({ providedIn: 'root' })
export class HostsService {
  evidence(id: string, kind: EvidenceKind, unit?: string) {
    return this.call<HostEvidence[]>('host_evidence', { id, kind, unit });
  }
  exportMetadata() { return invoke<unknown>('export_inventory_metadata'); }
  backupInventory() { return invoke<unknown>('backup_inventory'); }
  restoreInventory(source: string, approvedRevision?: string) {
    return invoke<InventoryRestorePreview>('restore_inventory', { source, approvedRevision });
  }
  importHosts(source: string, reviewedRows?: number[]) {
    return invoke<InventoryImportRow[]>('import_inventory_hosts', { source, reviewedRows });
  }
  readonly desktop = isTauri();
  readonly systemInfo = signal<Record<string, HostSystemInfo>>({});
  private readonly systemRequests = new Map<string, Promise<InventorySystemResponse>>();
  private pending: Pending[] = [];
  private flushTimer?: ReturnType<typeof setTimeout>;
  private enqueue(id: string) {
    return new Promise<InventorySystemResponse>((resolve, reject) => {
      if (this.pending.some(item => item.id === id)) this.flush();
      this.pending.push({ id, resolve, reject });
      if (this.pending.length === 4) this.flush();
      else this.flushTimer ??= setTimeout(() => this.flush(), 8);
    });
  }
  private flush() {
    clearTimeout(this.flushTimer);
    this.flushTimer = undefined;
    const batch = this.pending;
    this.pending = [];
    if (!batch.length) return;
    if (batch.length === 1) {
      const [item] = batch;
      void this.call<InventorySystemResponse>('host_system_info', { id: item.id }).then(item.resolve, item.reject);
      return;
    }
    const waiting = new Map(batch.map(item => [item.id, item]));
    const fail = (error: unknown) => {
      for (const item of waiting.values()) item.reject(error);
      waiting.clear();
    };
    try {
      const progress = new Channel<Observation>(({ id, result }) => {
        const item = waiting.get(id);
        if (!item) return;
        waiting.delete(id);
        if ('Ok' in result) item.resolve(result.Ok);
        else item.reject(result.Err);
      });
      void this.call<void>('host_system_batch', { ids: [...waiting.keys()], progress }).then(() => {
        // Large channel messages may arrive after the command response.
        if (waiting.size) setTimeout(() => fail('Missing system observation.'), 5000);
      }, fail);
    } catch (error) { fail(error); }
  }
  system(host: Host) {
    const key = JSON.stringify([host.id, connectionKey(host)]);
    let request = this.systemRequests.get(key);
    if (!request) {
      request = this.enqueue(host.id)
        .finally(() => this.systemRequests.delete(key));
      this.systemRequests.set(key, request);
    }
    return request;
  }

  private call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (!this.desktop) return Promise.reject(new Error('Host inventory requires the Linux desktop app.'));
    return invoke<T>(command, args);
  }

  startHtop(id: string, cols: number, rows: number) { return this.call<string>('start_htop', { id, cols, rows }); }
  pollHtop(sessionId: string) { return this.call<HtopFrame>('poll_htop', { sessionId }); }
  inputHtop(sessionId: string, data: string) { return this.call<void>('input_htop', { sessionId, data }); }
  resizeHtop(sessionId: string, cols: number, rows: number) { return this.call<void>('resize_htop', { sessionId, cols, rows }); }
  stopHtop(sessionId: string) { return this.call<void>('stop_htop', { sessionId }); }
  inspect(id: string) { return this.call<HostOverview>('inspect_host', { id }); }
  review(id: string, action: HostAction) { return this.call<ActionReview>('review_host_action', { id, action }); }
  start(reviewId: string, terminal: string) { return this.call<HostOperation>('start_host_action', { reviewId, terminal }); }
  operation(id: string, operationId: string) { return this.call<HostOperation>('get_host_operation', { id, operationId }); }
  portScans() { return this.call<PortScanRun[]>('list_port_scans'); }
  startPortScan(hostId: string, scope: 'common' | 'full') { return this.call<PortScanRun>('start_port_scan', { hostId, scope }); }
  latestPortScan(hostId: string) { return this.call<PortScanRun | null>('latest_port_scan', { hostId }); }
  async list(withFacts = false) {
    type Row = Host & { facts?: Pick<HostSystemInfo, 'name' | 'hostname' | 'kernel' | 'updatedAt' | 'uptimeSeconds'> };
    const rows = await this.call<Row[]>('list_hosts', withFacts ? { withFacts } : undefined);
    if (!withFacts) return rows;
    const hosts = rows.map(({ id, settings }) => ({ id, settings }));
    this.systemInfo.update(current => {
      const next = { ...current };
      for (const { id, settings, facts } of rows) {
        if (!facts?.name || !facts.updatedAt) continue;
        const key = connectionKey({ id, settings });
        if (current[id]?.settings === key && (current[id].pending || current[id].updatedAt >= facts.updatedAt)) continue;
        next[id] = { settings: key, name: facts.name, hostname: facts.hostname, kernel: facts.kernel,
          updatedAt: facts.updatedAt, uptimeSeconds: facts.uptimeSeconds ?? undefined, pending: false, error: '' };
      }
      return next;
    });
    return hosts;
  }
  hostTrust(id: string) { return this.call<TrustReview>('host_trust', { id }); }
  identities() { return this.call<IdentityOptions>('list_identities'); }
  terminals() { return this.call<Terminal[]>('list_terminals'); }
  editTag(expected: Host[], tag: string, add: boolean, rules: [string, string][]) {
    return this.call<Host[]>('edit_inventory_tag', { expected, tag, add, rules });
  }
  save(id: string | null, settings: HostInput) { return this.call<Host>('save_host', { id, settings }); }
  delete(id: string) { return this.call<void>('delete_host', { id }); }
  connect(id: string, terminal: string) { return this.call<void>('connect_host', { id, terminal }); }
}
