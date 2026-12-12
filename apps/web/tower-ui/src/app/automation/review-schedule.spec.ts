import { due, ReviewSchedule, validSchedule } from './review-schedule';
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
