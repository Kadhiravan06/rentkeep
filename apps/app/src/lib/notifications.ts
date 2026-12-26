import {
  cancel,
  isPermissionGranted,
  pending,
  requestPermission,
  Schedule,
  sendNotification,
} from '@tauri-apps/plugin-notification';
import { dueReminders } from './reminders';
import type { ReminderView } from './types';

export const NOTIFY_INTERVAL_MS = 30_000;

export async function ensureNotificationPermission(): Promise<boolean> {
  try {
    if (await isPermissionGranted()) {
      return true;
    }
    return (await requestPermission()) === 'granted';
  } catch {
    return false;
  }
}

/** Stable non-negative 31-bit FNV-1a hash used as the Android notification id. */
export function reminderNotificationId(id: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i += 1) {
    hash ^= id.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash & 0x7fffffff;
}

export async function dispatchDueReminders(
  reminders: ReminderView[],
  nowMs: number,
  notified: Set<string>,
  getPermission: () => Promise<boolean> = ensureNotificationPermission,
): Promise<string[]> {
  const due = dueReminders(reminders, nowMs, notified);
  if (due.length === 0) {
    return [];
  }
  const granted = await getPermission();
  if (!granted) {
    return [];
  }
  const sent: string[] = [];
  for (const reminder of due) {
    sendNotification({
      title: 'tenant-evidence reminder',
      body: reminder.title,
    });
    notified.add(reminder.id);
    sent.push(reminder.id);
  }
  return sent;
}

/**
 * Replaces pending scheduled notifications with the current future incomplete reminders.
 * Used on Android, where the OS delivers scheduled reminders even while the app is closed.
 * Past-due reminders stay with `dispatchDueReminders`; failures are best-effort.
 */
export async function syncScheduledReminders(
  reminders: ReminderView[],
  nowMs: number,
): Promise<string[]> {
  try {
    const future = reminders.filter(
      (reminder) => reminder.completedAt === null && reminder.dueAt > nowMs,
    );
    const pendingNotifications = await pending();
    const pendingIds = pendingNotifications.map((notification) => notification.id);
    if (future.length === 0) {
      if (pendingIds.length > 0) {
        await cancel(pendingIds);
      }
      return [];
    }
    if (pendingIds.length > 0) {
      await cancel(pendingIds);
    }
    const granted = await ensureNotificationPermission();
    if (!granted) {
      return [];
    }
    const scheduled: string[] = [];
    for (const reminder of future) {
      sendNotification({
        id: reminderNotificationId(reminder.id),
        title: 'tenant-evidence reminder',
        body: reminder.title,
        schedule: Schedule.at(new Date(reminder.dueAt)),
      });
      scheduled.push(reminder.id);
    }
    return scheduled;
  } catch {
    return [];
  }
}
