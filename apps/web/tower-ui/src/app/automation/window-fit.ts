import type { MaintenanceWindow } from './maintenance-window';

/** Count real elapsed minutes until the first closed minute, including DST transitions. */
export function remainingMinutes(window: MaintenanceWindow, now: number): number {
  const clock = new Intl.DateTimeFormat('en-GB', {
    timeZone: window.zone, hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
  });
  const start = Math.floor(now / 60000);
  for (let offset = 0; offset <= 2880; offset++) {
    const [hour, minute] = clock.format((start + offset) * 60000).split(':').map(Number);
    const local = hour * 60 + minute;
    const open = window.startMinute < window.endMinute
      ? local >= window.startMinute && local < window.endMinute
      : local >= window.startMinute || local < window.endMinute;
    if (!open) return Math.max(0, Math.floor(((start + offset) * 60000 - now) / 60000));
  }
  return 0;
}

export function estimateFit(batches: string[][], minutes: number, duration: number) {
  if (!Number.isInteger(duration) || duration < 1 || duration > 1440) return undefined;
  const count = Math.min(batches.length, Math.floor(minutes / duration));
  return {
    count, fitting: batches.slice(0, count).flat(), remaining: batches.slice(count).flat(),
    required: batches.length * duration,
  };
}
