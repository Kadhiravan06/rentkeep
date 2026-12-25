import { describe, expect, it } from 'vitest';
import {
  datetimeLocalToMs,
  formatBytes,
  formatTimestamp,
  formatUtcTimestamp,
  localDateString,
  msToDatetimeLocal,
} from './time';

describe('time helpers', () => {
  const ms = new Date(2026, 11, 24, 9, 5).getTime();

  it('formats local timestamps with their UTC offset', () => {
    const offsetMinutes = -new Date(ms).getTimezoneOffset();
    const sign = offsetMinutes >= 0 ? '+' : '-';
    const abs = Math.abs(offsetMinutes);
    const offset = `UTC${sign}${String(Math.floor(abs / 60)).padStart(2, '0')}:${String(
      abs % 60,
    ).padStart(2, '0')}`;
    expect(formatTimestamp(ms)).toBe(`2026-12-24 09:05 (${offset})`);
    expect(formatTimestamp(Number.NaN)).toBe('—');
  });

  it('formats EXIF capture hints explicitly as UTC', () => {
    expect(formatUtcTimestamp(1_798_103_130_000)).toBe('2026-12-24 09:05 UTC');
    expect(formatUtcTimestamp(Number.NaN)).toBe('—');
  });

  it('uses the timestamp timezone across offsets and DST', () => {
    const env = (
      globalThis as {
        process?: { env: Record<string, string | undefined> };
      }
    ).process?.env;
    if (!env) {
      throw new Error('process.env is unavailable in this test runtime');
    }
    const original = env.TZ;
    try {
      env.TZ = 'America/New_York';
      expect(formatTimestamp(1_798_103_130_000)).toBe(
        '2026-12-24 04:05 (UTC-05:00)',
      );
      expect(formatUtcTimestamp(1_798_103_130_000)).toBe('2026-12-24 09:05 UTC');
      const summer = Date.UTC(2026, 6, 1, 12, 0, 0);
      expect(formatTimestamp(summer)).toBe('2026-07-01 08:00 (UTC-04:00)');
      expect(datetimeLocalToMs('2026-03-08T02:30')).toBeNull();
      expect(datetimeLocalToMs('2026-03-08T03:30')).not.toBeNull();
    } finally {
      if (original === undefined) {
        delete env.TZ;
      } else {
        env.TZ = original;
      }
    }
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

  it('formats local date strings for date inputs', () => {
    expect(localDateString(new Date(2026, 11, 25, 23, 59))).toBe('2026-12-25');
    expect(localDateString(new Date(2026, 0, 5))).toBe('2026-01-05');
  });

  it('formats byte sizes', () => {
    expect(formatBytes(7)).toBe('7 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(2 * 1024 * 1024)).toBe('2.0 MB');
  });
});
