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
  loadReminderMarkers,
  reminderNotificationId,
  saveReminderMarkers,
  syncScheduledReminders,
} from './notifications';
import type { ReminderMarkers } from './reminders';
import { makeReminder } from './test-fixtures';

const mockGranted = vi.mocked(isPermissionGranted);
const mockRequest = vi.mocked(requestPermission);
const mockSend = vi.mocked(sendNotification);
const mockPending = vi.mocked(pending);
const mockCancel = vi.mocked(cancel);

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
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
    const markers: ReminderMarkers = {};
    const sent = await dispatchDueReminders(reminders, now, markers);
    expect(sent).toEqual(['a', 'b']);
    expect(markers).toEqual({ a: 10_000, b: 9_000 });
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
    const second = await dispatchDueReminders(reminders, now, markers);
    expect(second).toEqual([]);
    expect(mockSend).not.toHaveBeenCalled();
    expect(mockGranted).not.toHaveBeenCalled();
  });

  it('does not ask for permission when nothing is due', async () => {
    const getPermission = vi.fn().mockResolvedValue(true);
    const markers: ReminderMarkers = {};
    const sent = await dispatchDueReminders(
      [makeReminder({ id: 'future', dueAt: 20_000 })],
      now,
      markers,
      getPermission,
    );
    expect(sent).toEqual([]);
    expect(getPermission).not.toHaveBeenCalled();
    expect(markers).toEqual({});
  });

  it('sends nothing and clears reservations when permission is denied', async () => {
    const markers: ReminderMarkers = {};
    const sent = await dispatchDueReminders(reminders, now, markers, async () => false);
    expect(sent).toEqual([]);
    expect(markers).toEqual({});
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('keeps going when one send rejects and only marks successful reminders', async () => {
    mockGranted.mockResolvedValue(true);
    mockSend
      .mockRejectedValueOnce(new Error('notification failed'))
      .mockResolvedValueOnce(undefined);
    const markers: ReminderMarkers = {};
    const sent = await dispatchDueReminders(reminders, now, markers);
    expect(sent).toEqual(['b']);
    expect(markers).toEqual({ b: 9_000 });
  });

  it('leaves reminders unmarked and skips sending when permission lookup rejects', async () => {
    const markers: ReminderMarkers = {};
    const sent = await dispatchDueReminders(
      [makeReminder({ id: 'a', dueAt: 10_000 })],
      now,
      markers,
      async () => {
        throw new Error('permission ipc failed');
      },
    );
    expect(sent).toEqual([]);
    expect(markers).toEqual({});
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('serializes overlapping dispatch calls so the same reminder is sent once', async () => {
    let resolvePermission!: (granted: boolean) => void;
    const getPermission = vi.fn(
      () =>
        new Promise<boolean>((resolve) => {
          resolvePermission = resolve;
        }),
    );
    mockSend.mockResolvedValue(undefined);
    const markers: ReminderMarkers = {};
    const first = dispatchDueReminders(
      [makeReminder({ id: 'a', dueAt: 10_000 })],
      now,
      markers,
      getPermission,
    );
    const second = dispatchDueReminders(
      [makeReminder({ id: 'a', dueAt: 10_000 })],
      now,
      markers,
      getPermission,
    );
    await waitForMicrotasks();
    expect(getPermission).toHaveBeenCalledTimes(1);
    expect(markers).toEqual({});
    resolvePermission(true);
    expect(await first).toEqual(['a']);
    expect(await second).toEqual([]);
    expect(getPermission).toHaveBeenCalledTimes(1);
    expect(mockSend).toHaveBeenCalledTimes(1);
    expect(markers).toEqual({ a: 10_000 });
  });
});

describe('reminder markers persistence', () => {
  it('loads and saves markers per vault and skips already delivered reminders after reload', async () => {
    const now = 10_000;
    const due = 9_000;
    const markers = loadReminderMarkers('vault-a');
    expect(markers).toEqual({});
    markers.reminder = due;
    saveReminderMarkers('vault-a', markers);
    saveReminderMarkers('vault-b', { other: 12_000 });

    const reloaded = loadReminderMarkers('vault-a');
    expect(reloaded).toEqual({ reminder: due });
    expect(loadReminderMarkers('vault-b')).toEqual({ other: 12_000 });
    const getPermission = vi.fn().mockResolvedValue(true);
    const sent = await dispatchDueReminders(
      [makeReminder({ id: 'reminder', dueAt: due })],
      now,
      reloaded,
      getPermission,
    );
    expect(sent).toEqual([]);
    expect(getPermission).not.toHaveBeenCalled();
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('does not redispatch an OS-scheduled reminder after a reload', async () => {
    mockGranted.mockResolvedValue(true);
    mockPending.mockResolvedValue([]);
    const future = makeReminder({ id: 'restart-r', title: 'Pay rent', dueAt: 20_000 });
    const markers = loadReminderMarkers('vault-restart');
    expect(await syncScheduledReminders([future], 10_000, markers)).toEqual([
      'restart-r',
    ]);
    saveReminderMarkers('vault-restart', markers);
    mockSend.mockClear();
    mockGranted.mockClear();

    // Simulate an app restart after the OS delivered the scheduled notification:
    // the reminder is now past due, but the persisted marker suppresses local dispatch.
    const reloaded = loadReminderMarkers('vault-restart');
    expect(await dispatchDueReminders([future], 25_000, reloaded)).toEqual([]);
    expect(mockGranted).not.toHaveBeenCalled();
    expect(mockSend).not.toHaveBeenCalled();
  });

  it('ignores corrupt stored marker data', () => {
    localStorage.setItem('tenant-evidence:reminder-markers:vault-bad', '{not json');
    expect(loadReminderMarkers('vault-bad')).toEqual({});
    localStorage.setItem('tenant-evidence:reminder-markers:vault-array', '[]');
    expect(loadReminderMarkers('vault-array')).toEqual({});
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
    const markers: ReminderMarkers = {};
    const scheduled = await syncScheduledReminders(reminders, now, markers);
    expect(scheduled).toEqual(['future']);
    expect(markers).toEqual({ future: 20_000 });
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

  it('requests permission only when future reminders exist and clears scheduled markers if denied', async () => {
    mockPending.mockResolvedValue([{ id: 4 }] as never);
    mockGranted.mockResolvedValue(false);
    mockRequest.mockResolvedValue('denied');
    const markers: ReminderMarkers = { future: 20_000 };
    const scheduled = await syncScheduledReminders([future], now, markers);
    expect(scheduled).toEqual([]);
    expect(markers).toEqual({});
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

  it('keeps scheduling other reminders when one schedule call rejects', async () => {
    mockGranted.mockResolvedValue(true);
    mockPending.mockResolvedValue([]);
    mockSend
      .mockRejectedValueOnce(new Error('schedule failed'))
      .mockResolvedValueOnce(undefined);
    const later = makeReminder({ id: 'later', title: 'Second', dueAt: 40_000 });
    const markers: ReminderMarkers = {};
    const scheduled = await syncScheduledReminders([future, later], now, markers);
    expect(scheduled).toEqual(['later']);
    expect(markers).toEqual({ later: 40_000 });
  });

  it('serializes overlapping sync calls so later state is applied last', async () => {
    mockGranted.mockResolvedValue(true);
    mockPending.mockResolvedValue([]);
    let resolveFirst!: () => void;
    mockSend.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveFirst = resolve;
        }),
    );
    const firstReminder = makeReminder({ id: 'first', title: 'First', dueAt: 30_000 });
    const secondReminder = makeReminder({ id: 'second', title: 'Second', dueAt: 40_000 });
    const first = syncScheduledReminders([firstReminder], now);
    const second = syncScheduledReminders([secondReminder], now);
    await waitForMicrotasks();
    expect(mockPending).toHaveBeenCalledTimes(1);
    resolveFirst();
    expect(await first).toEqual(['first']);
    expect(await second).toEqual(['second']);
    expect(mockPending).toHaveBeenCalledTimes(2);
    expect(mockSend).toHaveBeenLastCalledWith(
      expect.objectContaining({
        id: reminderNotificationId('second'),
        body: 'Second',
      }),
    );
  });

  it('swallows plugin errors from pending()', async () => {
    mockPending.mockRejectedValue(new Error('ipc unavailable'));
    expect(await syncScheduledReminders([future], now)).toEqual([]);
    expect(mockSend).not.toHaveBeenCalled();
  });
});

async function waitForMicrotasks(): Promise<void> {
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
}
