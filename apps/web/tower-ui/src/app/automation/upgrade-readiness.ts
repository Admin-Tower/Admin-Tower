import { DatePipe } from '@angular/common';
import { Component, Injectable, OnInit, computed, inject, signal } from '@angular/core';
import { MatButtonModule } from '@angular/material/button';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { InventorySelection } from '../hosts/inventory-selection.service';
import { AutomationService, AutomationTargets } from './automation.service';

interface Assessment {
  hostId: string;
  hostName: string;
  current: string | null;
  target: string | null;
  state: 'ready' | 'blocked' | 'unknown';
  issues: { message: string; nextStep: string }[];
}

@Injectable({ providedIn: 'root' })
class ReadinessRun {
  readonly pending = signal(false);
  readonly error = signal('');
  readonly completed = signal<number | null>(null);
  readonly results = signal<Assessment[]>([]);

  async check(targets: AutomationTargets) {
    if (this.pending()) return;
    this.pending.set(true);
    this.error.set('');
    try {
      this.results.set(await invoke<Assessment[]>('check_upgrade_readiness', { targets }));
      this.completed.set(Date.now());
    } catch (error) {
      this.error.set(String(error));
    } finally {
      this.pending.set(false);
    }
  }
}

@Component({
  selector: 'tower-upgrade-readiness',
  imports: [DatePipe, MatButtonModule, RouterLink],
  templateUrl: './upgrade-readiness.html',
})
export class UpgradeReadiness implements OnInit {
  private readonly inventory = inject(HostsService);
  private readonly automation = inject(AutomationService);
  readonly run = inject(ReadinessRun);
  readonly selection = inject(InventorySelection);
  readonly desktop = this.inventory.desktop;
  readonly loading = signal(true);
  readonly error = signal('');
  readonly hostId = inject(ActivatedRoute).snapshot.queryParamMap.get('host');
  readonly hosts = computed(() => this.hostId === null
    ? this.selection.selectedHosts()
    : this.selection.hosts().filter(host => host.id === this.hostId));
  readonly canCheck = computed(() => this.desktop && !this.loading() && !this.error() && !this.run.pending()
    && this.hosts().length > 0 && this.hosts().length <= 32 && (this.hostId !== null || !this.selection.missingCount()));
  readonly labels = { ready: 'Ready for pilot review', blocked: 'Blocked', unknown: 'Unknown' };

  async ngOnInit() {
    if (!this.desktop) return;
    try {
      const [hosts, groups] = await Promise.all([this.inventory.list(), this.automation.groups()]);
      this.selection.hosts.set(hosts);
      this.selection.groups.set(groups);
    } catch (error) {
      this.error.set(String(error));
    } finally {
      this.loading.set(false);
    }
  }

  check() {
    if (!this.canCheck()) return;
    return this.run.check(this.hostId === null
      ? this.selection.snapshot() : { hostIds: [this.hostId], groupIds: [] });
  }
}
