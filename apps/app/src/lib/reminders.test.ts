import { describe, expect, it } from 'vitest';
import { dueReminders, isReminderHandled } from './reminders';
import { makeReminder } from './test-fixtures';

describe('dueReminders', () => {
  const now = 10_000;

  it('returns reminders due at or before now that are not completed or handled', () => {
    const reminders = [
      makeReminder({ id: 'future', dueAt: 10_001 }),
      makeReminder({ id: 'exact', dueAt: 10_000 }),
      makeReminder({ id: 'overdue', dueAt: 9_000 }),
      makeReminder({ id: 'done', dueAt: 5_000, completedAt: 6_000 }),
      makeReminder({ id: 'notified', dueAt: 7_000 }),
    ];
    const result = dueReminders(reminders, now, { notified: 7_000 });
    expect(result.map((r) => r.id)).toEqual(['exact', 'overdue']);
  });

  it('matches markers by both reminder id and due time', () => {
    const reminder = makeReminder({ id: 'r', dueAt: 9_000 });
    expect(isReminderHandled({ r: 9_000 }, reminder)).toBe(true);
    expect(isReminderHandled({ r: 8_000 }, reminder)).toBe(false);
    expect(dueReminders([reminder], now, { r: 8_000 }).map((r) => r.id)).toEqual(['r']);
  });

  it('returns an empty array for an empty list or when nothing is due', () => {
    expect(dueReminders([], now, {})).toEqual([]);
    expect(
      dueReminders([makeReminder({ id: 'future', dueAt: 20_000 })], now, {}),
    ).toEqual([]);
  });
});
