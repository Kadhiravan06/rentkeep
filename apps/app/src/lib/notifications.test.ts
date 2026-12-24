import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/plugin-notification', () => ({
  isPermissionGranted: vi.fn(),
  requestPermission: vi.fn(),
  sendNotification: vi.fn(),
}));

import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from '@tauri-apps/plugin-notification';
import {
  dispatchDueReminders,
  ensureNotificationPermission,
} from './notifications';
import { makeReminder } from './test-fixtures';

const mockGranted = vi.mocked(isPermissionGranted);
const mockRequest = vi.mocked(requestPermission);
const mockSend = vi.mocked(sendNotification);

beforeEach(() => {
  vi.resetAllMocks();
});

describe('ensureNotificationPermission', () => {
  it('returns true when permission is already granted', async () => {
    mockGranted.mockResolvedValue(true);
    expect(await ensureNotificationPermission()).toBe(true);
    expect(mockRequest).not.toHaveBeenCalled();
  });

  it('requests permission when not granted', async () => {
    mockGranted.mockResolvedValue(false);
    mockRequest.mockResolvedValue('granted');
    expect(await ensureNotificationPermission()).toBe(true);
    expect(mockRequest).toHaveBeenCalledTimes(1);

    mockRequest.mockResolvedValue('denied');
    expect(await ensureNotificationPermission()).toBe(false);
  });

  it('returns false when the plugin throws', async () => {
    mockGranted.mockRejectedValue(new Error('no ipc'));
    expect(await ensureNotificationPermission()).toBe(false);
  });
});

describe('dispatchDueReminders', () => {
  const now = 10_000;
  const reminders = [
    makeReminder({ id: 'a', title: 'Call landlord', dueAt: 10_000 }),
    makeReminder({ id: 'b', title: 'Send photos', dueAt: 9_000 }),
    makeReminder({ id: 'future', title: 'Later', dueAt: 20_000 }),
    makeReminder({ id: 'done', title: 'Done', dueAt: 5_000, completedAt: 6_000 }),
  ];

  it('sends one notification per due reminder and remembers them', async () => {
    mockGranted.mockResolvedValue(true);
    const notified = new Set<string>();
    const sent = await dispatchDueReminders(reminders, now, notified);
    expect(sent).toEqual(['a', 'b']);
    expect([...notified]).toEqual(['a', 'b']);
    expect(mockSend).toHaveBeenCalledTimes(2);
    expect(mockSend).toHaveBeenCalledWith({
      title: 'tenant-evidence reminder',
      body: 'Call landlord',
    });
    expect(mockSend).toHaveBeenCalledWith({
      title: 'tenant-evidence reminder',
      body: 'Send photos',
    });

    mockSend.mockClear();
    mockGranted.mockClear();
    const second = await dispatchDueReminders(reminders, now, notified);
    expect(second).toEqual([]);
    expect(mockSend).not.toHaveBeenCalled();
    expect(mockGranted).not.toHaveBeenCalled();
  });

  it('does not ask for permission when nothing is due', async () => {
    const getPermission = vi.fn().mockResolvedValue(true);
    const notified = new Set<string>();
    const sent = await dispatchDueReminders(
      [makeReminder({ id: 'future', dueAt: 20_000 })],
      now,
      notified,
      getPermission,
    );
    expect(sent).toEqual([]);
    expect(getPermission).not.toHaveBeenCalled();
    expect(notified.size).toBe(0);
  });

  it('sends nothing and does not mark when permission is denied', async () => {
    const notified = new Set<string>();
    const sent = await dispatchDueReminders(reminders, now, notified, async () => false);
    expect(sent).toEqual([]);
    expect(notified.size).toBe(0);
    expect(mockSend).not.toHaveBeenCalled();
  });
});
