import type { ReminderView } from './types';

/** Reminder id -> dueAt (ms) that was already scheduled or delivered for a vault. */
export type ReminderMarkers = Record<string, number>;

export function isReminderHandled(
  markers: Readonly<ReminderMarkers>,
  reminder: ReminderView,
): boolean {
  return markers[reminder.id] === reminder.dueAt;
}

export function dueReminders(
  reminders: ReminderView[],
  nowMs: number,
  markers: Readonly<ReminderMarkers>,
): ReminderView[] {
  return reminders.filter(
    (reminder) =>
      reminder.completedAt === null &&
      reminder.dueAt <= nowMs &&
      !isReminderHandled(markers, reminder),
  );
}
