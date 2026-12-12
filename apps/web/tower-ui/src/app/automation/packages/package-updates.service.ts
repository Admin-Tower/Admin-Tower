import { Injectable } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { Host } from '../../hosts/hosts.service';
import { AutomationTargets } from '../automation.service';
import { HealthOutcomes } from '../health-outcomes';
import { MaintenanceWindow } from '../maintenance-window';

export type DeferredReason = 'held' | 'protected' | 'phased' | 'dependencies';
export interface BatchPolicy { size: number; failureLimit: number; tagLimit?: number; groupLimit?: number }

export interface PackagePlan {
  dependencyReview?: { name: string; protected: boolean; action: 'install' | 'replace' | 'remove'; fromVersion: string; toVersion: string }[];
  bootFreeMiB?: number | null;
  bootRequiredMiB?: number | null;
  kernelFlavor?: string | null;
  runningKernel?: string | null;
  bootTarget?: string | null;
  os: string;
  createdAt: number;
  packages: { name: string; fromVersion: string; toVersion: string }[];
  failedServices: string[];
  deferred: string[];
  deferredReasons?: Record<string, DeferredReason>;
  packageOrigins?: Record<string, 'security' | 'standard'>;
  applicationBaseline?: 'passed';
}
export interface PackageRun {
  kernel?: boolean;
  dependencies?: boolean;
  id: string;
  targetLabel: string;
  excluded?: { id: string; name: string; reason: string }[];
  phase: 'preview' | 'review' | 'apply' | 'canary-review' | 'paused' | 'finished';
  canaryHostId?: string;
  batchPolicy?: BatchPolicy;
  active: boolean;
  readOnly?: boolean;
  stopRequested: boolean;
  pauseRequested?: boolean;
  results: {
    installedVersions?: Record<string, string | null>;
    reviewChanges?: { added: string[]; removed: string[]; changed: PackagePlan['packages'] };
    healthOutcomes?: HealthOutcomes;
    observedAt?: number;
    host: Host;
    state: 'waiting' | 'ready' | 'launching' | 'running' | 'unknown' | 'successful' | 'failed' | 'skipped';
    message: string;
    logs?: string;
    logError?: string;
    plan: PackagePlan | null;
    rebootRequired: boolean;
  }[];
}
@Injectable({ providedIn: 'root' })
export class PackageUpdatesService {
  simulate(targets: AutomationTargets) { return invoke<PackageRun>('preview_packages', { targets, dependencies: true }); }
  preview(targets: AutomationTargets, kernel = false) { return invoke<PackageRun>('preview_packages', kernel ? { targets, kernel } : { targets }); }
  latest() { return invoke<PackageRun | null>('latest_packages'); }
  apply(runId: string, window?: MaintenanceWindow, canaryHostId?: string, batchPolicy?: BatchPolicy) {
    return invoke<PackageRun>('apply_packages', { runId, ...(window ? { window } : {}), ...(canaryHostId ? { canaryHostId } : {}), ...(batchPolicy ? { batchPolicy } : {}) });
  }
  refresh(runId: string) { return invoke<PackageRun>('refresh_packages', { runId }); }
  stop(runId: string) { return invoke<void>('stop_packages', { runId }); }
  pause(runId: string) { return invoke<void>('pause_packages', { runId }); }
}
