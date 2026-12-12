import { estimateFit, remainingMinutes } from './window-fit';

describe('maintenance window estimate', () => {
  it('respects overnight boundaries and rounds partial minutes down', () => {
    const window = { zone: 'UTC', startMinute: 1380, endMinute: 60 };
    expect(remainingMinutes(window, Date.parse('2026-03-15T23:30:01Z'))).toBe(89);
    expect(remainingMinutes(window, Date.parse('2026-03-16T01:00Z'))).toBe(0);
  });
  it('counts elapsed minutes through missing and repeated local hours', () => {
    const window = { zone: 'America/New_York', startMinute: 60, endMinute: 240 };
    expect(remainingMinutes(window, Date.parse('2026-03-08T06:00Z'))).toBe(120);
    expect(remainingMinutes(window, Date.parse('2026-11-01T05:00Z'))).toBe(240);
  });
  it('fits complete batches only and requires a valid duration', () => {
    expect(estimateFit([['a','b'], ['c']], 29, 15)).toEqual({ count: 1, fitting: ['a','b'], remaining: ['c'], required: 30 });
    expect(estimateFit([['a']], 30, 0)).toBeUndefined();
  });
});
