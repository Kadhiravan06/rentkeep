import type { ReminderView } from './types';

export function dueReminders(
  reminders: ReminderView[],
  nowMs: number,
  notified: ReadonlySet<string>,
): ReminderView[] {
  return reminders.filter(
    (reminder) =>
      reminder.completedAt === null &&
      reminder.dueAt <= nowMs &&
      !notified.has(reminder.id),
  );
}
