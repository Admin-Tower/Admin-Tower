import { Injectable } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { Host } from '../../hosts/hosts.service';
import { AutomationTargets } from '../automation.service';
import { HealthOutcomes } from '../health-outcomes';
import { MaintenanceWindow } from '../maintenance-window';

export const REBOOT_LABELS: Record<RebootRun['results'][number]['state'], string> = {
  waiting: 'Inspecting', ready: 'Ready for review', launching: 'Rebooting', running: 'Rebooting',
  unknown: 'Outcome unconfirmed', successful: 'Reboot verified', failed: 'Reboot needs attention', skipped: 'Reboot not started',
};

export interface BootObservation {
  bootId: string; sshStartup?: string; os: string; createdAt: number; requestedBy: string[];
  failedServices: string[]; applicationBaseline?: 'passed'; kernel?: string | null; uptimeSeconds?: number | null;
}

export interface RebootRun {
  id: string;
  targetLabel: string;
  excluded?: { id: string; name: string; reason: string }[];
  phase: 'preview' | 'review' | 'apply' | 'finished';
  minimumHealthy?: number;
  expectedKernel?: string;
  active: boolean;
  readOnly?: boolean;
  stopRequested: boolean;
  results: {
    recoveryTimedOut?: boolean;
    healthOutcomes?: HealthOutcomes;
    observedAt?: number;
    host: Host;
    state: 'waiting' | 'ready' | 'launching' | 'running' | 'unknown' | 'successful' | 'failed' | 'skipped';
    message: string;
    logs: string;
    rebootRequired: boolean;
    plan: BootObservation | null;
    observedBoot?: BootObservation;
  }[];
}
@Injectable({ providedIn: 'root' })
export class RebootsService {
  preview(targets: AutomationTargets) { return invoke<RebootRun>('preview_reboots', { targets }); }
  latest() { return invoke<RebootRun | null>('latest_reboots'); }
  apply(runId: string, window?: MaintenanceWindow, minimumHealthy?: number) {
    return invoke<RebootRun>('apply_reboots', { runId, ...(window ? { window } : {}), ...(minimumHealthy ? { minimumHealthy } : {}) });
  }
  refresh(runId: string) { return invoke<RebootRun>('refresh_reboots', { runId }); }
  stop(runId: string) { return invoke<void>('stop_reboots', { runId }); }
}
