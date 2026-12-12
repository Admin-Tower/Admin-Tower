import { due, forecast, ReviewSchedule, validSchedule } from './review-schedule';
const daily: ReviewSchedule = { zone: 'Europe/Rome', time: '10:00', weekday: -1, since: Date.parse('2026-12-01T10:00Z') };

it('delivers once at the configured local time and catches up only the latest missed review', () => {
  const occurrence = Date.parse('2026-12-02T09:00Z');
  expect(due(daily, occurrence - 1)).toBeUndefined();
  expect(due(daily, occurrence)).toBe(occurrence);
  expect(due({ ...daily, last: occurrence }, occurrence + 30000)).toBeUndefined();
  expect(due(daily, Date.parse('2026-12-12T12:15Z'))).toBe(Date.parse('2026-12-12T09:00Z'));
});
it('matches weekdays in the selected zone and rejects invalid schedules', () => {
  const weekly = { ...daily, weekday: 1 };
  expect(due(weekly, Date.parse('2026-12-10T18:00Z'))).toBe(Date.parse('2026-12-07T09:00Z'));
  expect(validSchedule({ ...daily, zone: 'Nowhere' })).toBe(false);
  expect(validSchedule({ ...daily, time: '25:01' })).toBe(false);
});

it('shows the skipped spring occurrence and the next three actual reminders', () => {
  const schedule = { ...daily, time: '02:30', zone: 'America/New_York' };
  const lines = forecast(schedule, Date.parse('2026-03-08T05:00Z'));
  expect(lines).toHaveLength(4);
  expect(lines[0]).toContain('2026-03-08 02:30 · skipped');
  expect(lines[1]).toContain('2026-03-09 02:30 · 2026-03-09 06:30 UTC');
  expect(lines[3]).toContain('2026-03-11');
});

it('previews only the first repeated time and suppresses duplicate delivery', () => {
  const now = Date.parse('2026-11-01T04:00Z');
  const schedule = { ...daily, time: '01:30', zone: 'America/New_York', since: now };
  const lines = forecast(schedule, now);
  expect(lines).toHaveLength(3);
  expect(lines[0]).toContain('05:30 UTC · repeated local time, first occurrence only');
  expect(due({ ...schedule, last: Date.parse('2026-11-01T05:30Z') }, Date.parse('2026-11-01T06:30Z'))).toBeUndefined();
  expect(forecast({ ...schedule, zone: 'invalid' }, now)).toEqual([]);
});
