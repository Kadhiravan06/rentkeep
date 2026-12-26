import { beforeEach, describe, expect, it, vi } from 'vitest';

const { mockScheduleAt } = vi.hoisted(() => ({
  mockScheduleAt: vi.fn((date: Date) => ({
    at: { date, repeating: false, allowWhileIdle: false },
  })),
}));

vi.mock('@tauri-apps/plugin-notification', () => ({
  isPermissionGranted: vi.fn(),
  requestPermission: vi.fn(),
  sendNotification: vi.fn(),
  pending: vi.fn(),
  cancel: vi.fn(),
  Schedule: { at: mockScheduleAt },
}));

import {
  cancel,
  isPermissionGranted,
  pending,
  requestPermission,
  sendNotification,
} from '@tauri-apps/plugin-notification';
import {
  dispatchDueReminders,
  ensureNotificationPermission,
  reminderNotificationId,
  syncScheduledReminders,
} from './notifications';
import { makeReminder } from './test-fixtures';

const mockGranted = vi.mocked(isPermissionGranted);
const mockRequest = vi.mocked(requestPermission);
const mockSend = vi.mocked(sendNotification);
const mockPending = vi.mocked(pending);
const mockCancel = vi.mocked(cancel);

beforeEach(() => {
  vi.resetAllMocks();
  mockScheduleAt.mockImplementation((date: Date) => ({
    at: { date, repeating: false, allowWhileIdle: false },
  }));
  mockPending.mockResolvedValue([]);
  mockCancel.mockResolvedValue(undefined);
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

describe('reminderNotificationId', () => {
  it('matches stable non-negative FNV-1a vectors and keeps ids distinct', () => {
    expect(reminderNotificationId('a')).toBe(0x640c292c);
    expect(reminderNotificationId('reminder-1')).toBe(0x56623495);
    expect(reminderNotificationId('reminder-2')).toBe(0x53622fdc);
    expect(reminderNotificationId('reminder-1')).not.toBe(
      reminderNotificationId('reminder-2'),
    );
    const id = reminderNotificationId('some-reminder-id');
    expect(id).toBeGreaterThanOrEqual(0);
    expect(id).toBeLessThan(2 ** 31);
  });
});

describe('syncScheduledReminders', () => {
  const now = 10_000;
  const future = makeReminder({ id: 'future', title: 'Later', dueAt: 20_000 });

  it('cancels pending notifications and schedules future incomplete reminders', async () => {
    mockGranted.mockResolvedValue(true);
    mockPending.mockResolvedValue([{ id: 7 }, { id: 9 }] as never);
    const reminders = [
      future,
      makeReminder({ id: 'past', title: 'Past', dueAt: 9_000 }),
      makeReminder({ id: 'done', title: 'Done', dueAt: 30_000, completedAt: 5_000 }),
    ];
    const scheduled = await syncScheduledReminders(reminders, now);
    expect(scheduled).toEqual(['future']);
    expect(mockPending).toHaveBeenCalledTimes(1);
    expect(mockCancel).toHaveBeenCalledWith([7, 9]);
    expect(mockGranted).toHaveBeenCalledTimes(1);
    expect(mockRequest).not.toHaveBeenCalled();
    const schedule = mockScheduleAt.mock.results[0].value;
    expect(mockScheduleAt).toHaveBeenCalledWith(new Date(20_000));
    expect(mockSend).toHaveBeenCalledTimes(1);
    expect(mockSend).toHaveBeenCalledWith({
      id: reminderNotificationId('future'),
      title: 'tenant-evidence reminder',
      body: 'Later',
      schedule,
    });
  });

  it('cancels pending notifications when no future reminders remain', async () => {
    mockPending.mockResolvedValue([{ id: 3 }] as never);
    const scheduled = await syncScheduledReminders(
      [
        makeReminder({ id: 'past', dueAt: 9_000 }),
        makeReminder({ id: 'done', dueAt: 30_000, completedAt: 5_000 }),
      ],
      now,
    );
    expect(scheduled).toEqual([]);
    expect(mockCancel).toHaveBeenCalledWith([3]);
    expect(mockGranted).not.toHaveBeenCalled();
    expect(mockRequest).not.toHaveBeenCalled();
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('requests permission only when future reminders exist and leaves them unscheduled if denied', async () => {
    mockPending.mockResolvedValue([{ id: 4 }] as never);
    mockGranted.mockResolvedValue(false);
    mockRequest.mockResolvedValue('denied');
    const scheduled = await syncScheduledReminders([future], now);
    expect(scheduled).toEqual([]);
    expect(mockCancel).toHaveBeenCalledWith([4]);
    expect(mockGranted).toHaveBeenCalledTimes(1);
    expect(mockRequest).toHaveBeenCalledTimes(1);
    expect(mockScheduleAt).not.toHaveBeenCalled();
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('schedules each future reminder with its own deterministic id', async () => {
    mockGranted.mockResolvedValue(true);
    mockPending.mockResolvedValue([]);
    const later = makeReminder({ id: 'later', title: 'Second', dueAt: 40_000 });
    const scheduled = await syncScheduledReminders([future, later], now);
    expect(scheduled).toEqual(['future', 'later']);
    expect(mockSend).toHaveBeenNthCalledWith(1, {
      id: reminderNotificationId('future'),
      title: 'tenant-evidence reminder',
      body: 'Later',
      schedule: mockScheduleAt.mock.results[0].value,
    });
    expect(mockSend).toHaveBeenNthCalledWith(2, {
      id: reminderNotificationId('later'),
      title: 'tenant-evidence reminder',
      body: 'Second',
      schedule: mockScheduleAt.mock.results[1].value,
    });
  });

  it('swallows plugin errors', async () => {
    mockPending.mockRejectedValue(new Error('ipc unavailable'));
    expect(await syncScheduledReminders([future], now)).toEqual([]);
    expect(mockSend).not.toHaveBeenCalled();

    mockPending.mockResolvedValue([]);
    mockGranted.mockResolvedValue(true);
    mockSend.mockImplementationOnce(() => {
      throw new Error('schedule failed');
    });
    expect(await syncScheduledReminders([future], now)).toEqual([]);
  });
});
