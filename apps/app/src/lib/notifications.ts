import {
  cancel,
  isPermissionGranted,
  pending,
  requestPermission,
  Schedule,
  sendNotification,
} from '@tauri-apps/plugin-notification';
import { dueReminders, type ReminderMarkers } from './reminders';
import type { ReminderView } from './types';

export const NOTIFY_INTERVAL_MS = 30_000;
const MARKER_STORAGE_PREFIX = 'tenant-evidence:reminder-markers:';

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

export function loadReminderMarkers(vaultId: string): ReminderMarkers {
  const markers: ReminderMarkers = {};
  try {
    if (typeof localStorage === 'undefined') {
      return markers;
    }
    const raw = localStorage.getItem(`${MARKER_STORAGE_PREFIX}${vaultId}`);
    if (!raw) {
      return markers;
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return markers;
    }
    for (const [id, dueAt] of Object.entries(parsed)) {
      if (typeof dueAt === 'number' && Number.isFinite(dueAt)) {
        markers[id] = dueAt;
      }
    }
  } catch {
    return {};
  }
  return markers;
}

export function saveReminderMarkers(vaultId: string, markers: ReminderMarkers): void {
  try {
    if (typeof localStorage === 'undefined') {
      return;
    }
    localStorage.setItem(
      `${MARKER_STORAGE_PREFIX}${vaultId}`,
      JSON.stringify(markers),
    );
  } catch {
    // storage unavailable or full: dispatch still deduplicates within the session
  }
}

function pruneMarkers(markers: ReminderMarkers, reminders: ReminderView[]): void {
  const current = new Map(reminders.map((reminder) => [reminder.id, reminder.dueAt]));
  for (const id of Object.keys(markers)) {
    if (current.get(id) !== markers[id]) {
      delete markers[id];
    }
  }
}

let notificationChain: Promise<void> = Promise.resolve();

/** Serialize notification plugin operations so dispatch/schedule never interleave. */
function enqueueNotificationOp<T>(op: () => Promise<T>): Promise<T> {
  const next = notificationChain.then(op, op);
  notificationChain = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

async function performDispatchDueReminders(
  reminders: ReminderView[],
  nowMs: number,
  markers: ReminderMarkers,
  getPermission: () => Promise<boolean>,
): Promise<string[]> {
  const due = dueReminders(reminders, nowMs, markers);
  if (due.length === 0) {
    return [];
  }
  let granted = false;
  try {
    granted = await getPermission();
  } catch {
    granted = false;
  }
  if (!granted) {
    return [];
  }
  const sent: string[] = [];
  for (const reminder of due) {
    // Markers are only updated after the plugin confirms delivery; failures stay
    // unmarked so the next interval can retry.
    if (markers[reminder.id] === reminder.dueAt) {
      continue;
    }
    try {
      await sendNotification({
        title: 'tenant-evidence reminder',
        body: reminder.title,
      });
      markers[reminder.id] = reminder.dueAt;
      sent.push(reminder.id);
    } catch {
      // leave unmarked for retry
    }
  }
  return sent;
}

export function dispatchDueReminders(
  reminders: ReminderView[],
  nowMs: number,
  markers: ReminderMarkers,
  getPermission: () => Promise<boolean> = ensureNotificationPermission,
): Promise<string[]> {
  return enqueueNotificationOp(() =>
    performDispatchDueReminders(reminders, nowMs, markers, getPermission),
  );
}

async function performSyncScheduledReminders(
  reminders: ReminderView[],
  nowMs: number,
  markers: ReminderMarkers,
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
      pruneMarkers(markers, reminders);
      return [];
    }
    if (pendingIds.length > 0) {
      await cancel(pendingIds);
    }
    const granted = await ensureNotificationPermission();
    if (!granted) {
      for (const reminder of future) {
        if (markers[reminder.id] === reminder.dueAt) {
          delete markers[reminder.id];
        }
      }
      pruneMarkers(markers, reminders);
      return [];
    }
    const scheduled: string[] = [];
    for (const reminder of future) {
      try {
        await sendNotification({
          id: reminderNotificationId(reminder.id),
          title: 'tenant-evidence reminder',
          body: reminder.title,
          schedule: Schedule.at(new Date(reminder.dueAt)),
        });
        markers[reminder.id] = reminder.dueAt;
        scheduled.push(reminder.id);
      } catch {
        if (markers[reminder.id] === reminder.dueAt) {
          delete markers[reminder.id];
        }
      }
    }
    pruneMarkers(markers, reminders);
    return scheduled;
  } catch {
    return [];
  }
}

/**
 * Replaces pending scheduled notifications with the current future incomplete reminders.
 * Used on Android, where the OS delivers scheduled reminders even while the app is closed.
 * Calls are serialized so a stale sync cannot cancel or overwrite a newer one; past-due
 * reminders stay with `dispatchDueReminders`; failures are best-effort.
 */
export function syncScheduledReminders(
  reminders: ReminderView[],
  nowMs: number,
  markers: ReminderMarkers = {},
): Promise<string[]> {
  return enqueueNotificationOp(() =>
    performSyncScheduledReminders(reminders, nowMs, markers),
  );
}
