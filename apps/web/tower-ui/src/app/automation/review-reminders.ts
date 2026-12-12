import { DestroyRef, Injectable, InjectionToken, inject, signal } from '@angular/core';
import { Router } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { MaintenanceTemplates, Template } from './maintenance-templates';
import { due } from './review-schedule';

export const REVIEW_NOTIFICATION = new InjectionToken('Review notification', {
  providedIn: 'root', factory: () => (action: string) => invoke<boolean>('notify_maintenance', { action, outcome: 'review' }),
});

@Injectable({ providedIn: 'root' })
export class ReviewReminders {
  private readonly notifyDesktop = inject(REVIEW_NOTIFICATION);
  private readonly store = inject(MaintenanceTemplates);
  private readonly router = inject(Router);
  readonly pending = signal<Template[]>([]);
  readonly warning = signal('');
  constructor() {
    if (!inject(HostsService).desktop) return;
    this.check();
    const timer = setInterval(() => this.check(), 30000);
    inject(DestroyRef).onDestroy(() => clearInterval(timer));
  }
  check(now = Date.now()) {
    for (const item of this.store.entries()) {
      if (!item.schedule) continue;
      const last = due(item.schedule, now);
      if (!last) continue;
      const updated = { ...item, schedule: { ...item.schedule, last } };
      this.store.updateSchedule(updated, true);
      this.pending.update(list => [...list.filter(entry => entry.name !== item.name || entry.action !== item.action), updated]);
      void this.notify(updated);
    }
    this.pending.update(list => list.filter(entry => this.store.entries().includes(entry)));
  }
  dismiss(item: Template) {
    this.pending.update(list => list.filter(entry => entry !== item));
  }
  open(item: Template) {
    this.dismiss(item);
    if (!this.store.entries().includes(item)) return;
    this.store.focus.set(item);
    void this.router.navigate(['/automation', item.action === 'reboot' ? 'reboot' : 'packages']);
  }
  private async notify(item: Template) {
    try {
      if (await this.notifyDesktop(item.action)) this.open(item);
    } catch { this.warning.set('Desktop notifications unavailable. Review reminders are shown here.'); }
  }
}
