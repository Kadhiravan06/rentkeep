import { describe, expect, it } from 'vitest';
import { dueReminders } from './reminders';
import { makeReminder } from './test-fixtures';

describe('dueReminders', () => {
  const now = 10_000;

  it('returns reminders due at or before now that are not completed or notified', () => {
    const reminders = [
      makeReminder({ id: 'future', dueAt: 10_001 }),
      makeReminder({ id: 'exact', dueAt: 10_000 }),
      makeReminder({ id: 'overdue', dueAt: 9_000 }),
      makeReminder({ id: 'done', dueAt: 5_000, completedAt: 6_000 }),
      makeReminder({ id: 'notified', dueAt: 7_000 }),
    ];
    const result = dueReminders(reminders, now, new Set(['notified']));
    expect(result.map((r) => r.id)).toEqual(['exact', 'overdue']);
  });

  it('returns an empty array for an empty list or when nothing is due', () => {
    expect(dueReminders([], now, new Set())).toEqual([]);
    expect(
      dueReminders([makeReminder({ id: 'future', dueAt: 20_000 })], now, new Set()),
    ).toEqual([]);
  });
});
