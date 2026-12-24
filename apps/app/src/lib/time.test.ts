import { describe, expect, it } from 'vitest';
import {
  datetimeLocalToMs,
  formatBytes,
  formatTimestamp,
  msToDatetimeLocal,
} from './time';

describe('time helpers', () => {
  const ms = new Date(2026, 11, 24, 9, 5).getTime();

  it('formats local timestamps', () => {
    expect(formatTimestamp(ms)).toBe('2026-12-24 09:05');
    expect(formatTimestamp(Number.NaN)).toBe('—');
  });

  it('round-trips datetime-local values', () => {
    expect(msToDatetimeLocal(ms)).toBe('2026-12-24T09:05');
    expect(datetimeLocalToMs(msToDatetimeLocal(ms))).toBe(ms);
    expect(datetimeLocalToMs('2026-12-24T09:05:30')).toBe(
      new Date(2026, 11, 24, 9, 5, 30).getTime(),
    );
  });

  it('rejects invalid or empty datetime-local values', () => {
    expect(datetimeLocalToMs('2026-02-29T10:00')).toBeNull();
    expect(datetimeLocalToMs('2026-13-01T10:00')).toBeNull();
    expect(datetimeLocalToMs('')).toBeNull();
    expect(datetimeLocalToMs('not a date')).toBeNull();
    expect(datetimeLocalToMs('2026-12-24T25:00')).toBeNull();
    expect(datetimeLocalToMs('2024-02-29T23:59')).toBe(
      new Date(2024, 1, 29, 23, 59).getTime(),
    );
  });

  it('formats byte sizes', () => {
    expect(formatBytes(7)).toBe('7 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(2 * 1024 * 1024)).toBe('2.0 MB');
  });
});
