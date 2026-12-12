import { estimateFit, remainingMinutes } from './window-fit';
import { Component, computed, DestroyRef, inject, input, OnInit, output, signal } from '@angular/core';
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
        @if (available(); as time) {
          <label>Estimated minutes per batch
            <input type="number" min="1" max="1440" step="1" [ngModel]="duration()" (ngModelChange)="duration.set($event)">
          </label>
          <p>{{ time.minutes }} full minutes left in the current window.</p>
          @if (fit(); as estimate) {
            <p>Estimated fit · {{ estimate.count }} of {{ batches().length }} batches · {{ estimate.required }} minutes for all batches</p>
            <p>Expected to fit · {{ estimate.fitting.join(', ') || 'None' }}</p>
            @if (estimate.remaining.length) { <p class="text-amber-800">Outside estimate · {{ estimate.remaining.join(', ') }}</p> }
            <p class="text-xs">Assumes each batch finishes in the time entered and all checks pass. The server checks the window before each start.</p>
          } @else { <p>Enter a whole number of minutes from 1 to 1440.</p> }
        }
        @if (!window()) { <p role="status">Enter two distinct times and a valid time zone.</p> }
      }
    </fieldset>
  `,
})
export class MaintenanceWindowReview implements OnInit {
  readonly batches = input<string[][]>([]);
  readonly duration = signal(15);
  private readonly now = signal(Date.now());
  readonly available = computed(() => {
    const window = this.window();
    return window && this.enabled() ? { minutes: remainingMinutes(window, this.now()) } : undefined;
  });
  readonly fit = computed(() => estimateFit(this.batches(), this.available()?.minutes ?? 0, this.duration()));
  constructor() {
    const timer = setInterval(() => this.now.set(Date.now()), 15000);
    inject(DestroyRef).onDestroy(() => clearInterval(timer));
  }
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
