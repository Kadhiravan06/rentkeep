import {
  isPermissionGranted,
  requestPermission,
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
