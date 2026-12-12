export interface ReviewSchedule {
  zone: string;
  time: string;
  weekday: number; // -1 daily, otherwise Sunday = 0
  since: number;
  last?: number;
}

export function validSchedule(value: ReviewSchedule) {
  if (!value || typeof value.zone !== 'string' || !value.zone || typeof value.time !== 'string' ||
      !/^([01]\d|2[0-3]):[0-5]\d$/.test(value.time) || !Number.isInteger(value.weekday) ||
      value.weekday < -1 || value.weekday > 6 || !Number.isSafeInteger(value.since) ||
      (value.last !== undefined && !Number.isSafeInteger(value.last))) return false;
  try { Intl.DateTimeFormat('en', { timeZone: value.zone }); return true; } catch { return false; }
}

const day = 86400000;
function localClock(zone: string) {
  const format = new Intl.DateTimeFormat('en-GB', {
    timeZone: zone, year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
  });
  return (instant: number) => {
    const fields = Object.fromEntries(format.formatToParts(instant).map(part => [part.type, Number(part.value)]));
    return Date.UTC(fields['year'], fields['month'] - 1, fields['day'], fields['hour'], fields['minute']);
  };
}

// A wall time can correspond to zero, one or two real instants. Use the first on overlap.
export function occurrences(schedule: ReviewSchedule, now: number, daysBefore = 0, daysAfter = 23) {
  const local = localClock(schedule.zone);
  const today = Math.floor(local(now) / day) * day;
  const [hours, minutes] = schedule.time.split(':').map(Number);
  const results: { wall: string; instants: number[] }[] = [];
  for (let i = -daysBefore; i <= daysAfter; i++) {
    const wall = today + day * i + (hours * 60 + minutes) * 60000;
    if (schedule.weekday !== -1 && new Date(wall).getUTCDay() !== schedule.weekday) continue;
    const offsets = new Set([wall - day, wall, wall + day].map(time => local(time) - time));
    const instants = [...offsets].map(offset => wall - offset).filter(time => local(time) === wall).sort((a,b) => a - b);
    results.push({ wall: new Date(wall).toISOString().slice(0, 16).replace('T', ' '), instants });
  }
  return results;
}

export function due(schedule: ReviewSchedule, now: number) {
  const after = Math.max(schedule.since, schedule.last ?? 0);
  return occurrences(schedule, now, 8, 0).map(entry => entry.instants[0])
    .filter(time => time > after && time <= now).pop();
}

export function forecast(schedule: ReviewSchedule, now: number) {
  if (!validSchedule(schedule)) return [];
  const currentWall = new Date(localClock(schedule.zone)(now)).toISOString().slice(0, 16).replace('T', ' ');
  const lines: string[] = [];
  let upcoming = 0;
  for (const { wall, instants } of occurrences(schedule, now, 0, 32)) {
    if (!instants.length) {
      if (wall > currentWall) lines.push(wall + ' · skipped because this local time does not exist');
      continue;
    }
    if (instants[0] <= now) continue;
    const utc = new Date(instants[0]).toISOString().slice(0, 16).replace('T', ' ');
    lines.push(wall + ' · ' + utc + ' UTC' + (instants.length > 1 ? ' · repeated local time, first occurrence only' : ''));
    if (++upcoming === 3) break;
  }
  return lines;
}
