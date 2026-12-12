import { Component, computed, input, OnInit, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

export interface MaintenanceWindow {
  zone: string;
  startMinute: number;
  endMinute: number;
}

@Component({
  selector: 'tower-maintenance-window',
  imports: [FormsModule],
  template: `
    <fieldset class="my-3 grid gap-2 text-sm" [disabled]="disabled()">
      <legend>Maintenance window</legend>
      <label><input type="checkbox" [ngModel]="enabled()" (ngModelChange)="enabled.set($event); publish()"> Limit when new hosts can start</label>
      @if (enabled()) {
        <div class="flex flex-wrap gap-3">
          <label>Starts <input type="time" [ngModel]="start()" (ngModelChange)="start.set($event); publish()"></label>
          <label>Ends <input type="time" [ngModel]="end()" (ngModelChange)="end.set($event); publish()"></label>
          <label>Time zone <input [ngModel]="zone()" (ngModelChange)="zone.set($event); publish()" maxlength="100"></label>
        </div>
        <p>{{ start() }} to {{ end() }} in {{ zone() }}. Hosts already started continue to be monitored.</p>
        @if (!window()) { <p role="status">Enter two distinct times and a valid time zone.</p> }
      }
    </fieldset>
  `,
})
export class MaintenanceWindowReview implements OnInit {
  readonly disabled = input(false);
  readonly changed = output<MaintenanceWindow | null | undefined>();
  readonly initial = input<MaintenanceWindow | null | undefined>(null);
  ngOnInit() {
    const value = this.initial();
    if (!value) return;
    const time = (minutes: number) => [Math.floor(minutes / 60), minutes % 60].map(n => String(n).padStart(2, '0')).join(':');
    this.enabled.set(true);
    this.zone.set(value.zone);
    this.start.set(time(value.startMinute));
    this.end.set(time(value.endMinute));
  }
  readonly enabled = signal(false);
  readonly start = signal('01:00');
  readonly end = signal('04:00');
  readonly zone = signal(Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC');
  readonly window = computed(() => {
    const toMinutes = (time: string) => {
      if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(time)) return -1;
      const [hour, minute] = time.split(':').map(Number);
      return hour * 60 + minute;
    };
    const startMinute = toMinutes(this.start());
    const endMinute = toMinutes(this.end());
    const zone = this.zone().trim();
    if (!zone || startMinute < 0 || endMinute < 0 || startMinute === endMinute) return undefined;
    try { Intl.DateTimeFormat(undefined, { timeZone: zone }); }
    catch { return undefined; }
    return { startMinute, endMinute, zone };
  });
  publish() { this.changed.emit(this.enabled() ? this.window() : null); }
}
