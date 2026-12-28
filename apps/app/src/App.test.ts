import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';

vi.mock('./lib/api', () => ({
  LAST_VAULT_KEY: 'tenant-evidence:last-vault-path',
  createVault: vi.fn(),
  openVault: vi.fn(),
  closeVault: vi.fn(),
  verifyVault: vi.fn(),
  addRoom: vi.fn(),
  renameRoom: vi.fn(),
  deleteRoom: vi.fn(),
  appendEntry: vi.fn(),
  getMedia: vi.fn(),
  inspectMedia: vi.fn(),
  searchEntries: vi.fn(),
  createReminder: vi.fn(),
  updateReminder: vi.fn(),
  completeReminder: vi.fn(),
  deleteReminder: vi.fn(),
  exportEvidencePack: vi.fn(),
  platformInfo: vi.fn(),
  createLiveVault: vi.fn(),
  openLiveVault: vi.fn(),
  importLiveVault: vi.fn(),
  pickMediaSource: vi.fn(),
  exportVaultCopy: vi.fn(),
  exportEvidencePackShare: vi.fn(),
  shareFile: vi.fn(),
  discardIncomingFile: vi.fn(),
}));

vi.mock('./lib/dialogs', () => ({
  pickVaultToOpen: vi.fn(),
  pickVaultToCreate: vi.fn(),
  pickMediaPaths: vi.fn(),
  pickExportDirectory: vi.fn(),
}));

vi.mock('./lib/notifications', () => ({
  NOTIFY_INTERVAL_MS: 30_000,
  dispatchDueReminders: vi.fn(),
  syncScheduledReminders: vi.fn(),
  loadReminderMarkers: vi.fn(),
  saveReminderMarkers: vi.fn(),
}));

import * as api from './lib/api';
import * as dialogs from './lib/dialogs';
import * as notifications from './lib/notifications';
import { LAST_VAULT_KEY } from './lib/api';
import {
  makePlatformInfo,
  makeReminder,
  makeSnapshot,
  makeVerification,
} from './lib/test-fixtures';
import { datetimeLocalToMs } from './lib/time';

const openVault = vi.mocked(api.openVault);
const createVault = vi.mocked(api.createVault);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(notifications.dispatchDueReminders).mockResolvedValue([]);
  vi.mocked(notifications.syncScheduledReminders).mockResolvedValue([]);
  vi.mocked(notifications.loadReminderMarkers).mockReturnValue({});
  vi.mocked(notifications.saveReminderMarkers).mockImplementation(() => {});
  vi.mocked(api.platformInfo).mockResolvedValue(makePlatformInfo());
  localStorage.clear();
});

afterEach(() => {
  cleanup();
});

describe('App shell', () => {
  it('shows the product name and required wording', () => {
    render(App);
    expect(screen.getByRole('heading', { name: /tenant-evidence/i })).toBeTruthy();
    expect(screen.getByText(/tamper-evident evidence record/i)).toBeTruthy();
    expect(screen.getByText(/not legal advice/i)).toBeTruthy();
  });

  it('opens a vault from the gate, stores last path and shows info', async () => {
    const path = '/tmp/vault.sqlite3';
    vi.mocked(dialogs.pickVaultToOpen).mockResolvedValue(path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          vaultId: 'vault-abc',
          entryCount: 2,
          chainHead: 'cd'.repeat(32),
          verification: makeVerification({
            ok: true,
            entriesChecked: 2,
            mediaChecked: 1,
          }),
          readOnly: false,
        },
      }),
    );
    render(App);
    await fireEvent.click(screen.getByRole('button', { name: /open vault/i }));
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    expect(openVault).toHaveBeenCalledWith(path);
    expect(localStorage.getItem(LAST_VAULT_KEY)).toBe(path);
    expect(screen.getByText(/vault-abc/)).toBeTruthy();
    expect(screen.getByText('cd'.repeat(32))).toBeTruthy();
    expect(screen.getByText(/Verification passed: 2 entries, 1 media checked/i)).toBeTruthy();
    const exportButton = screen.getByRole('button', {
      name: /export full evidence pack/i,
    }) as HTMLButtonElement;
    expect(exportButton.disabled).toBe(false);
  });

  it('creates a vault from the gate', async () => {
    const path = '/tmp/new.sqlite3';
    vi.mocked(dialogs.pickVaultToCreate).mockResolvedValue(path);
    createVault.mockResolvedValue(makeSnapshot({ info: { path, vaultId: 'vault-new' } }));
    render(App);
    await fireEvent.click(screen.getByRole('button', { name: /create vault/i }));
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    expect(createVault).toHaveBeenCalledWith(path);
    expect(localStorage.getItem(LAST_VAULT_KEY)).toBe(path);
  });

  it('shows an error and re-enables controls when a vault dialog rejects', async () => {
    vi.mocked(dialogs.pickVaultToOpen).mockRejectedValue(new Error('dialog failed'));
    vi.mocked(dialogs.pickVaultToCreate).mockRejectedValue(new Error('save dialog failed'));
    render(App);
    const open = screen.getByRole('button', { name: /open vault/i }) as HTMLButtonElement;
    const create = screen.getByRole('button', { name: /create vault/i }) as HTMLButtonElement;
    await fireEvent.click(open);
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('dialog failed');
    expect(open.disabled).toBe(false);
    expect(create.disabled).toBe(false);

    await fireEvent.click(create);
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('save dialog failed');
    });
    expect(create.disabled).toBe(false);
  });

  it('auto-opens the last vault from localStorage', async () => {
    const path = '/tmp/last.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({ info: { path, vaultId: 'vault-last' } }),
    );
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    expect(openVault).toHaveBeenCalledWith(path);
    expect(dialogs.pickVaultToOpen).not.toHaveBeenCalled();
  });

  it('drops a missing last vault and shows the gate error without creating it', async () => {
    const path = '/tmp/missing.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockRejectedValue(new Error(`vault not found or unreadable: ${path}`));
    render(App);
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('vault not found or unreadable');
    expect(localStorage.getItem(LAST_VAULT_KEY)).toBeNull();
    expect(api.createVault).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: /open vault/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /create vault/i })).toBeTruthy();
  });

  it('shows the failure banner and blocks export for a failed snapshot', async () => {
    const path = '/tmp/tampered.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 2,
            failureReason: "stored column 'body' does not match payload",
            chainHead: 'ef'.repeat(32),
          }),
        },
      }),
    );
    render(App);
    const banner = await screen.findByRole('alert');
    expect(banner.textContent).toContain('Verification failed at entry 2');
    expect(banner.textContent).toContain("stored column 'body' does not match payload");
    expect(banner.textContent).toContain('read-only');
    const exportButton = screen.getByRole('button', {
      name: /export full evidence pack/i,
    }) as HTMLButtonElement;
    expect(exportButton.disabled).toBe(true);
    const exportDate = screen.getByLabelText('Export date') as HTMLInputElement;
    expect(exportDate.disabled).toBe(true);
  });

  it('exports evidence pack with chosen date and directory', async () => {
    const path = '/tmp/export-vault.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path, vaultId: 'vault-export' } }));
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    const exportEvidencePack = vi.mocked(api.exportEvidencePack);
    exportEvidencePack.mockResolvedValue({
      path: '/tmp/exports/evidence-pack-2026-12-25',
      exportDate: '2026-12-25',
      entryCount: 2,
      mediaCount: 1,
      chainHead: 'cd'.repeat(32),
      manifestSha256: 'ef'.repeat(32),
    });
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    const exportDate = screen.getByLabelText('Export date') as HTMLInputElement;
    await fireEvent.input(exportDate, { target: { value: '2026-12-25' } });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await waitFor(() => {
      expect(exportEvidencePack).toHaveBeenCalledWith('2026-12-25', '/tmp/exports');
    });
    const status = await screen.findByText(/Exported evidence pack to/);
    expect(status.textContent).toContain(
      'Exported evidence pack to /tmp/exports/evidence-pack-2026-12-25',
    );
    expect(status.textContent).toContain('ef'.repeat(32));
    expect(screen.queryByText(/implemented in M3/i)).toBeNull();
  });

  it('cancels export without calling backend', async () => {
    const path = '/tmp/export-cancel.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path } }));
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue(null);
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await waitFor(() => {
      expect(dialogs.pickExportDirectory).toHaveBeenCalled();
    });
    expect(api.exportEvidencePack).not.toHaveBeenCalled();
    expect(screen.queryByText(/Exported evidence pack/)).toBeNull();
  });

  it('shows export error and refreshes verification to read-only', async () => {
    const path = '/tmp/export-fail.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path } }));
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    vi.mocked(api.exportEvidencePack).mockRejectedValue(
      new Error('verification failed at entry 1: entry hash does not match payload; the vault is read-only'),
    );
    vi.mocked(api.verifyVault).mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
      }),
    );
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await waitFor(() => {
      expect(api.verifyVault).toHaveBeenCalled();
      const alerts = screen.getAllByRole('alert').map((el) => el.textContent ?? '');
      expect(alerts.some((text) => text.includes('verification failed at entry 1'))).toBe(true);
      expect(alerts.some((text) => text.includes('Verification failed at entry 1'))).toBe(true);
    });
    const exportButton = screen.getByRole('button', {
      name: /export full evidence pack/i,
    }) as HTMLButtonElement;
    expect(exportButton.disabled).toBe(true);
    const exportDate = screen.getByLabelText('Export date') as HTMLInputElement;
    expect(exportDate.disabled).toBe(true);
  });

  it('clears export notice after successful re-verify', async () => {
    const path = '/tmp/export-reverify.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    const snapshot = makeSnapshot({ info: { path } });
    openVault.mockResolvedValue(snapshot);
    vi.mocked(api.verifyVault).mockResolvedValue(snapshot);
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    vi.mocked(api.exportEvidencePack).mockResolvedValue({
      path: '/tmp/exports/evidence-pack-2026-12-25',
      exportDate: '2026-12-25',
      entryCount: 0,
      mediaCount: 0,
      chainHead: '0'.repeat(64),
      manifestSha256: 'ef'.repeat(32),
    });
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await screen.findByText(/Exported evidence pack/);
    await fireEvent.click(screen.getByRole('button', { name: 'Re-verify' }));
    await waitFor(() => {
      expect(api.verifyVault).toHaveBeenCalled();
      expect(screen.queryByText(/Exported evidence pack/)).toBeNull();
    });
  });
});

describe('App timeline and detail wiring', () => {
  const entry = makeEntryFixture();

  function makeEntryFixture() {
    return {
      seq: 1,
      id: 'entry-1',
      kind: 'condition',
      title: 'Leaking tap',
      body: 'Kitchen sink drips',
      occurredAt: null,
      recordedAt: 1_700_000_000_000,
      room: 'Kitchen',
      roomId: 'room-1',
      supersedesId: null,
      prevHash: '12'.repeat(32),
      entryHash: 'ab'.repeat(32),
      media: [],
    };
  }

  it('shows timeline entries for a verified snapshot', async () => {
    const path = '/tmp/timeline.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        entries: [entry],
        rooms: [{ id: 'room-1', name: 'Kitchen', sortOrder: 0 }],
      }),
    );
    render(App);
    await waitFor(() => {
      expect(screen.getByText('Leaking tap')).toBeTruthy();
    });
    const add = screen.getByRole('button', { name: 'Add entry' }) as HTMLButtonElement;
    expect(add.disabled).toBe(false);
  });

  it('still shows entries and disables Add entry for a read-only snapshot', async () => {
    const path = '/tmp/tampered-timeline.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
        entries: [entry],
      }),
    );
    render(App);
    const banner = await screen.findByRole('alert');
    expect(banner.textContent).toContain('Verification failed at entry 1');
    expect(screen.getByText('Leaking tap')).toBeTruthy();
    const add = screen.getByRole('button', { name: 'Add entry' }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
  });

  it('shows entry detail with hashes after clicking an entry', async () => {
    const path = '/tmp/detail.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ entries: [entry] }));
    render(App);
    const row = await screen.findByRole('button', { name: /Leaking tap/ });
    await fireEvent.click(row);
    expect(await screen.findByText('ab'.repeat(32))).toBeTruthy();
    expect(screen.getByText('12'.repeat(32))).toBeTruthy();
    expect(screen.getByText('Kitchen sink drips')).toBeTruthy();
    const close = screen.getByRole('button', { name: /close detail/i });
    await fireEvent.click(close);
    await waitFor(() => {
      expect(screen.queryByText('Kitchen sink drips')).toBeNull();
    });
  });

  it('opens the add-entry form from the timeline and closes it on cancel', async () => {
    const path = '/tmp/add.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ entries: [entry] }));
    render(App);
    const add = await screen.findByRole('button', { name: 'Add entry' });
    await fireEvent.click(add);
    expect(await screen.findByRole('button', { name: 'Save entry' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Save entry' })).toBeNull();
    });
  });
});

describe('App rooms and search wiring', () => {
  const roomKitchen = { id: 'room-1', name: 'Kitchen', sortOrder: 0 };
  const entry = {
    seq: 1,
    id: 'entry-1',
    kind: 'condition',
    title: 'Leaking tap',
    body: 'Kitchen sink drips',
    occurredAt: null,
    recordedAt: 1_700_000_000_000,
    room: 'Kitchen',
    roomId: 'room-1',
    supersedesId: null,
    prevHash: '12'.repeat(32),
    entryHash: 'ab'.repeat(32),
    media: [],
  };

  it('shows rooms and adds a room through addRoom', async () => {
    const path = '/tmp/rooms.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ rooms: [roomKitchen] }));
    const addRoom = vi.mocked(api.addRoom);
    addRoom.mockResolvedValue(
      makeSnapshot({
        rooms: [roomKitchen, { id: 'room-2', name: 'Bathroom', sortOrder: 1 }],
      }),
    );
    render(App);
    const roomsTab = await screen.findByRole('button', { name: 'Rooms' });
    await fireEvent.click(roomsTab);
    expect(await screen.findByText('Kitchen')).toBeTruthy();
    const input = screen.getByLabelText('New room name') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'Bathroom' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add room' }));
    await waitFor(() => {
      expect(addRoom).toHaveBeenCalledWith('Bathroom');
    });
    expect(await screen.findByText('Bathroom')).toBeTruthy();
    expect(input.value).toBe('');
  });

  it('disables room mutations when read-only while search still works and opens detail', async () => {
    const path = '/tmp/readonly-search.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
        rooms: [roomKitchen],
        entries: [entry],
      }),
    );
    const searchEntries = vi.mocked(api.searchEntries);
    searchEntries.mockResolvedValue([entry]);
    render(App);
    await screen.findByRole('alert');

    await fireEvent.click(screen.getByRole('button', { name: 'Rooms' }));
    const add = (await screen.findByRole('button', { name: 'Add room' })) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    const rename = screen.getByRole('button', { name: 'Rename' }) as HTMLButtonElement;
    expect(rename.disabled).toBe(true);
    const del = screen.getByRole('button', { name: 'Delete' }) as HTMLButtonElement;
    expect(del.disabled).toBe(true);

    await fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    const input = screen.getByLabelText('Search timeline') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'tap' } });
    const submit = screen.getAllByRole('button', { name: 'Search' });
    await fireEvent.click(submit[submit.length - 1]);
    await waitFor(() => {
      expect(searchEntries).toHaveBeenCalledWith('tap');
    });
    const result = await screen.findByRole('button', {
      name: /Leaking tap/,
    });
    await fireEvent.click(result);
    expect(await screen.findByText('Kitchen sink drips')).toBeTruthy();
    expect(screen.getByText('ab'.repeat(32))).toBeTruthy();
  });
});


describe('App reminders wiring', () => {
  it('shows reminders from a read-only snapshot and disables Add reminder', async () => {
    const path = '/tmp/readonly-reminders.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
        reminders: [makeReminder({ id: 'r1', title: 'Call landlord', dueAt: 1_700_000_000_000 })],
      }),
    );
    render(App);
    await screen.findByRole('alert');
    await fireEvent.click(screen.getByRole('button', { name: 'Reminders' }));
    expect(await screen.findByText('Call landlord')).toBeTruthy();
    expect(
      screen.getByText('Verification failed: reminders are read-only.'),
    ).toBeTruthy();
    const add = screen.getByRole('button', { name: 'Add reminder' }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
  });

  it('creates a reminder and updates the snapshot', async () => {
    const path = '/tmp/reminders.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot());
    const createReminder = vi.mocked(api.createReminder);
    createReminder.mockResolvedValue(
      makeSnapshot({
        reminders: [makeReminder({ id: 'r-new', title: 'Pay rent', dueAt: 1_700_000_000_000 })],
      }),
    );
    render(App);
    await fireEvent.click(await screen.findByRole('button', { name: 'Reminders' }));
    const title = (await screen.findByLabelText('Title')) as HTMLInputElement;
    await fireEvent.input(title, { target: { value: 'Pay rent' } });
    const due = screen.getByLabelText('Due at') as HTMLInputElement;
    const dueLocal = '2026-12-24T09:05';
    await fireEvent.input(due, { target: { value: dueLocal } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add reminder' }));
    await waitFor(() => {
      expect(createReminder).toHaveBeenCalledWith(
        'Pay rent',
        datetimeLocalToMs(dueLocal),
        null,
      );
    });
    expect(await screen.findByText('Pay rent')).toBeTruthy();
    expect(await screen.findByRole('button', { name: 'Edit' })).toBeTruthy();
  });

  it('clears export notice when switching tabs', async () => {
    const path = '/tmp/export-tab.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path } }));
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    vi.mocked(api.exportEvidencePack).mockResolvedValue({
      path: '/tmp/exports/evidence-pack-2026-12-25',
      exportDate: '2026-12-25',
      entryCount: 0,
      mediaCount: 0,
      chainHead: '0'.repeat(64),
      manifestSha256: 'ef'.repeat(32),
    });
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await screen.findByText(/Exported evidence pack/);
    await fireEvent.click(screen.getByRole('button', { name: 'Rooms' }));
    await waitFor(() => {
      expect(screen.queryByText(/Exported evidence pack/)).toBeNull();
    });
  });

  it('clears export notice when re-verification fails', async () => {
    const path = '/tmp/export-reverify-fail.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    const snapshot = makeSnapshot({ info: { path } });
    openVault.mockResolvedValue(snapshot);
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    vi.mocked(api.exportEvidencePack).mockResolvedValue({
      path: '/tmp/exports/evidence-pack-2026-12-25',
      exportDate: '2026-12-25',
      entryCount: 0,
      mediaCount: 0,
      chainHead: '0'.repeat(64),
      manifestSha256: 'ef'.repeat(32),
    });
    vi.mocked(api.verifyVault).mockResolvedValue(
      makeSnapshot({
        info: {
          path,
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
      }),
    );
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await screen.findByText(/Exported evidence pack/);
    await fireEvent.click(screen.getByRole('button', { name: 'Re-verify' }));
    await waitFor(() => {
      expect(api.verifyVault).toHaveBeenCalled();
      expect(screen.queryByText(/Exported evidence pack/)).toBeNull();
      expect(screen.getByText(/Verification failed at entry 1/)).toBeTruthy();
    });
  });

  it('notes that exported original photos keep embedded metadata', async () => {
    const path = '/tmp/export-hint.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path } }));
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    expect(screen.getByText(/embedded EXIF\/GPS metadata/i)).toBeTruthy();
  });

  it('keeps desktop reminder dispatch local and never schedules mobile notifications', async () => {
    const path = '/tmp/desktop-reminders.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(
      makeSnapshot({
        info: { path },
        reminders: [
          makeReminder({
            id: 'desktop-future',
            title: 'Later',
            dueAt: Date.now() + 60_000,
          }),
        ],
      }),
    );
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await waitFor(() => {
      expect(notifications.dispatchDueReminders).toHaveBeenCalled();
    });
    expect(notifications.syncScheduledReminders).not.toHaveBeenCalled();
  });

  it('clears export notice when re-verification errors', async () => {
    const path = '/tmp/export-reverify-error.sqlite3';
    localStorage.setItem(LAST_VAULT_KEY, path);
    openVault.mockResolvedValue(makeSnapshot({ info: { path } }));
    vi.mocked(dialogs.pickExportDirectory).mockResolvedValue('/tmp/exports');
    vi.mocked(api.exportEvidencePack).mockResolvedValue({
      path: '/tmp/exports/evidence-pack-2026-12-25',
      exportDate: '2026-12-25',
      entryCount: 0,
      mediaCount: 0,
      chainHead: '0'.repeat(64),
      manifestSha256: 'ef'.repeat(32),
    });
    vi.mocked(api.verifyVault).mockRejectedValue(new Error('vault verification unavailable'));
    render(App);
    await waitFor(() => {
      expect(screen.getByText(path)).toBeTruthy();
    });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await screen.findByText(/Exported evidence pack/);
    await fireEvent.click(screen.getByRole('button', { name: 'Re-verify' }));
    await waitFor(() => {
      expect(screen.queryByText(/Exported evidence pack/)).toBeNull();
      expect(screen.getByText(/vault verification unavailable/)).toBeTruthy();
    });
  });
});

describe('App mobile flows', () => {
  const LIVE_PATH = '/data/user/0/dev.tenantevidence.app/files/vault.sqlite3';

  function mobilePlatform(liveVaultExists: boolean) {
    return makePlatformInfo({
      platform: 'android',
      mobile: true,
      liveVaultPath: LIVE_PATH,
      liveVaultExists,
    });
  }

  function mobileSnapshot(overrides: Parameters<typeof makeSnapshot>[0] = {}) {
    return makeSnapshot({
      ...overrides,
      info: {
        path: LIVE_PATH,
        vaultId: 'vault-mobile',
        ...(overrides.info ?? {}),
      },
    });
  }

  it('shows mobile gate actions and one-writer guidance when no live vault exists', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(false));
    render(App);
    expect(
      await screen.findByRole('button', { name: 'Create live vault' }),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Import vault file' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Open live vault' })).toBeNull();
    expect(screen.getByText(/one device at a time/i)).toBeTruthy();
    expect(screen.getByText(/never merged/i)).toBeTruthy();
    expect(api.openLiveVault).not.toHaveBeenCalled();
  });

  it('auto-opens an existing live vault on mobile', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    const openLiveVault = vi.mocked(api.openLiveVault);
    openLiveVault.mockResolvedValue(mobileSnapshot());
    localStorage.setItem(LAST_VAULT_KEY, '/tmp/desktop-only.sqlite3');
    render(App);
    await waitFor(() => {
      expect(screen.getByText(LIVE_PATH)).toBeTruthy();
    });
    expect(openLiveVault).toHaveBeenCalledTimes(1);
    expect(openVault).not.toHaveBeenCalled();
    expect(dialogs.pickVaultToOpen).not.toHaveBeenCalled();
  });

  it('creates the app-private live vault from the mobile gate', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(false));
    const createLiveVault = vi.mocked(api.createLiveVault);
    createLiveVault.mockResolvedValue(mobileSnapshot());
    render(App);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'Create live vault' }),
    );
    await waitFor(() => {
      expect(screen.getByText(LIVE_PATH)).toBeTruthy();
    });
    expect(createLiveVault).toHaveBeenCalledTimes(1);
    expect(createVault).not.toHaveBeenCalled();
    expect(screen.getByText(/Evidence pack ZIP|android share sheet/i)).toBeTruthy();
    expect(screen.getByText(/One writer at a time/i)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Export vault copy' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Import vault copy' })).toBeTruthy();
  });

  it('imports a vault file from the gate without confirmation when no live vault exists', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(false));
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    const importLiveVault = vi.mocked(api.importLiveVault);
    importLiveVault.mockResolvedValue(mobileSnapshot());
    render(App);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'Import vault file' }),
    );
    await waitFor(() => {
      expect(screen.getByText(LIVE_PATH)).toBeTruthy();
    });
    expect(confirm).not.toHaveBeenCalled();
    expect(importLiveVault).toHaveBeenCalledTimes(1);
    expect(screen.getByText(/Imported vault copy/i)).toBeTruthy();
  });

  it('confirms replacement before importing over an existing live vault', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    const importLiveVault = vi.mocked(api.importLiveVault);
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    render(App);
    await screen.findByText(LIVE_PATH);
    const importButton = screen.getByRole('button', { name: 'Import vault copy' });
    await fireEvent.click(importButton);
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(confirm.mock.calls[0][0]).toMatch(/replaces the current live vault/i);
    expect(importLiveVault).not.toHaveBeenCalled();

    const replacement = mobileSnapshot({
      info: { vaultId: 'vault-replaced', entryCount: 3 },
      entries: [],
    });
    importLiveVault.mockResolvedValue(replacement);
    confirm.mockReturnValue(true);
    await fireEvent.click(importButton);
    await waitFor(() => {
      expect(screen.getByText('vault-replaced')).toBeTruthy();
    });
    expect(confirm).toHaveBeenCalledTimes(2);
    expect(importLiveVault).toHaveBeenCalledTimes(1);
    expect(screen.getByText(/Imported vault copy/i)).toBeTruthy();
  });

  it('confirms replacement for a gate import when a live vault already exists', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockRejectedValue(new Error('vault unreadable'));
    const importLiveVault = vi.mocked(api.importLiveVault);
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    render(App);
    const importButton = await screen.findByRole('button', {
      name: 'Import vault file',
    });
    await fireEvent.click(importButton);
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(importLiveVault).not.toHaveBeenCalled();
    confirm.mockReturnValue(true);
    importLiveVault.mockResolvedValue(mobileSnapshot());
    await fireEvent.click(importButton);
    await waitFor(() => {
      expect(screen.getByText(LIVE_PATH)).toBeTruthy();
    });
    expect(importLiveVault).toHaveBeenCalledTimes(1);
  });

  it('treats a cancelled vault picker as a no-op', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    vi.mocked(api.importLiveVault).mockResolvedValue(null);
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Import vault copy' }));
    await waitFor(() => {
      expect(api.importLiveVault).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByText(LIVE_PATH)).toBeTruthy();
    expect(screen.queryByText(/Imported vault copy/i)).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(
      (screen.getByRole('button', { name: 'Import vault copy' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);
  });

  it('shows errors and re-enables controls when mobile import fails', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    vi.mocked(api.importLiveVault).mockRejectedValue(
      new Error('not a tenant-evidence vault'),
    );
    vi.mocked(api.verifyVault).mockResolvedValue(mobileSnapshot());
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Import vault copy' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('not a tenant-evidence vault');
    expect(api.verifyVault).toHaveBeenCalled();
    expect(
      (screen.getByRole('button', { name: 'Import vault copy' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);
  });

  it('returns to the gate when import fails and the reopened session is gone', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    vi.mocked(api.importLiveVault).mockRejectedValue(
      new Error('could not reopen imported vault'),
    );
    vi.mocked(api.verifyVault).mockRejectedValue(new Error('no vault is open'));
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Import vault copy' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Open live vault' })).toBeTruthy();
    });
    expect(screen.queryByText(LIVE_PATH)).toBeNull();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('could not reopen imported vault');
  });

  it('disables vault-copy export when the vault is read-only', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(
      mobileSnapshot({
        info: {
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
      }),
    );
    render(App);
    await screen.findByText(LIVE_PATH);
    const button = screen.getByRole('button', {
      name: 'Export vault copy',
    }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    await fireEvent.click(button);
    expect(api.exportVaultCopy).not.toHaveBeenCalled();
    expect(api.shareFile).not.toHaveBeenCalled();
  });

  it('exports a mobile evidence pack ZIP and opens the share sheet', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    const shareExport = vi.mocked(api.exportEvidencePackShare);
    shareExport.mockResolvedValue({
      archivePath: '/cache/share/evidence-pack-2026-12-25.zip',
      archiveFilename: 'evidence-pack-2026-12-25.zip',
      exportDate: '2026-12-25',
      entryCount: 2,
      mediaCount: 1,
      chainHead: 'cd'.repeat(32),
      manifestSha256: 'ef'.repeat(32),
    });
    const shareFile = vi.mocked(api.shareFile);
    shareFile.mockResolvedValue(undefined);
    render(App);
    await screen.findByText(LIVE_PATH);
    const exportDate = screen.getByLabelText('Export date') as HTMLInputElement;
    await fireEvent.input(exportDate, { target: { value: '2026-12-25' } });
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await waitFor(() => {
      expect(shareExport).toHaveBeenCalledWith('2026-12-25');
      expect(shareFile).toHaveBeenCalledWith(
        '/cache/share/evidence-pack-2026-12-25.zip',
        'application/zip',
        'evidence-pack-2026-12-25.zip',
      );
    });
    expect(dialogs.pickExportDirectory).not.toHaveBeenCalled();
    const status = await screen.findByText(/Exported evidence pack ZIP/);
    expect(status.textContent).toContain('evidence-pack-2026-12-25.zip');
    expect(status.textContent).toContain('ef'.repeat(32));
  });

  it('exports a mobile vault copy, shares it and shows one-writer guidance', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    const exportVaultCopy = vi.mocked(api.exportVaultCopy);
    exportVaultCopy.mockResolvedValue({
      path: '/cache/share/tenant-evidence-vault-vault-11.sqlite3',
      filename: 'tenant-evidence-vault-vault-11.sqlite3',
      byteLen: 8192,
    });
    const shareFile = vi.mocked(api.shareFile);
    shareFile.mockResolvedValue(undefined);
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Export vault copy' }));
    await waitFor(() => {
      expect(exportVaultCopy).toHaveBeenCalledTimes(1);
      expect(shareFile).toHaveBeenCalledWith(
        '/cache/share/tenant-evidence-vault-vault-11.sqlite3',
        'application/octet-stream',
        'tenant-evidence-vault-vault-11.sqlite3',
      );
    });
    const status = await screen.findByText(/Exported vault copy/);
    expect(status.textContent).toContain('One writer at a time');
    expect(status.textContent).toContain('never merged');
  });

  it('shows mobile export errors and refreshes verification', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    vi.mocked(api.exportEvidencePackShare).mockRejectedValue(
      new Error('verification failed at entry 1: entry hash does not match payload; the vault is read-only'),
    );
    vi.mocked(api.verifyVault).mockResolvedValue(
      mobileSnapshot({
        info: {
          readOnly: true,
          verification: makeVerification({
            ok: false,
            failureSeq: 1,
            failureReason: 'entry hash does not match payload',
          }),
        },
      }),
    );
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: /export full evidence pack/i }));
    await waitFor(() => {
      expect(api.verifyVault).toHaveBeenCalled();
      const alerts = screen.getAllByRole('alert').map((el) => el.textContent ?? '');
      expect(alerts.some((text) => text.includes('verification failed at entry 1'))).toBe(true);
      expect(alerts.some((text) => text.includes('Verification failed at entry 1'))).toBe(true);
    });
    expect(api.shareFile).not.toHaveBeenCalled();
    expect(
      (screen.getByRole('button', { name: /export full evidence pack/i }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it('mobile close keeps the live vault flag and returns to the open gate', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    vi.mocked(api.openLiveVault).mockResolvedValue(mobileSnapshot());
    vi.mocked(api.closeVault).mockResolvedValue(undefined);
    render(App);
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Close vault' }));
    expect(
      await screen.findByRole('button', { name: 'Open live vault' }),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Import vault file' })).toBeTruthy();
    expect(localStorage.getItem(LAST_VAULT_KEY)).toBeNull();
  });

  it('uses mobile capture buttons in the add-entry form', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(false));
    vi.mocked(api.createLiveVault).mockResolvedValue(mobileSnapshot());
    render(App);
    await fireEvent.click(
      await screen.findByRole('button', { name: 'Create live vault' }),
    );
    await screen.findByText(LIVE_PATH);
    await fireEvent.click(screen.getByRole('button', { name: 'Add entry' }));
    expect(await screen.findByRole('button', { name: 'Take photo' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Add photos' })).toBeTruthy();
  });

  it('loads and clears persisted per-vault markers on complete, delete and update', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    const dueAt = 1_700_000_000_000;
    const reminders = [
      makeReminder({ id: 'complete-r', title: 'Complete me', dueAt }),
      makeReminder({ id: 'delete-r', title: 'Delete me', dueAt }),
      makeReminder({ id: 'update-r', title: 'Update me', dueAt }),
    ];
    const snapshot = mobileSnapshot({ reminders });
    vi.mocked(api.openLiveVault).mockResolvedValue(snapshot);
    const loaded = { 'complete-r': dueAt, 'delete-r': dueAt, 'update-r': dueAt };
    const saved: Record<string, number>[] = [];
    vi.mocked(notifications.loadReminderMarkers).mockReturnValue(loaded);
    vi.mocked(notifications.saveReminderMarkers).mockImplementation((_vaultId, markers) => {
      saved.push({ ...markers });
    });
    vi.mocked(api.completeReminder).mockResolvedValue(
      mobileSnapshot({
        reminders: [
          { ...reminders[0], completedAt: Date.now() },
          reminders[1],
          reminders[2],
        ],
      }),
    );
    vi.mocked(api.deleteReminder).mockResolvedValue(
      mobileSnapshot({
        reminders: [{ ...reminders[0], completedAt: Date.now() }, reminders[2]],
      }),
    );
    vi.mocked(api.updateReminder).mockResolvedValue(
      mobileSnapshot({
        reminders: [
          { ...reminders[0], completedAt: Date.now() },
          { ...reminders[2], dueAt: dueAt + 5_000 },
        ],
      }),
    );
    render(App);
    await screen.findByText(LIVE_PATH);
    await waitFor(() => {
      expect(notifications.loadReminderMarkers).toHaveBeenCalledWith('vault-mobile');
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Reminders' }));
    await screen.findByText('Complete me');
    const row = (title: string) => screen.getByText(title).closest('li') as HTMLElement;
    await fireEvent.click(within(row('Complete me')).getByRole('button', { name: 'Complete' }));
    await waitFor(() => {
      expect(
        saved.some(
          (m) => !('complete-r' in m) && 'delete-r' in m && 'update-r' in m,
        ),
      ).toBe(true);
    });
    await fireEvent.click(within(row('Delete me')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(
        saved.some(
          (m) => !('complete-r' in m) && !('delete-r' in m) && 'update-r' in m,
        ),
      ).toBe(true);
    });
    await fireEvent.click(within(row('Update me')).getByRole('button', { name: 'Edit' }));
    const dueInput = screen.getByLabelText('Due at') as HTMLInputElement;
    await fireEvent.input(dueInput, { target: { value: '2026-12-25T10:00' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => {
      expect(api.updateReminder).toHaveBeenCalled();
      expect(saved.some((m) => !('update-r' in m))).toBe(true);
    });
  });

  it('schedules future mobile reminders once per change and skips duplicate dispatch', async () => {
    vi.mocked(api.platformInfo).mockResolvedValue(mobilePlatform(true));
    const dueAt = Date.now() + 60_000;
    const futureReminder = makeReminder({
      id: 'future-r',
      title: 'Pay rent',
      dueAt,
    });
    const snapshot = mobileSnapshot({ reminders: [futureReminder] });
    vi.mocked(api.openLiveVault).mockResolvedValue(snapshot);
    const sync = vi.mocked(notifications.syncScheduledReminders);
    sync.mockResolvedValue(['future-r']);
    const dispatch = vi.mocked(notifications.dispatchDueReminders);
    render(App);
    await screen.findByText(LIVE_PATH);
    await waitFor(() => {
      expect(sync).toHaveBeenCalledTimes(1);
    });
    expect(sync).toHaveBeenCalledWith(
      [futureReminder],
      expect.any(Number),
      expect.any(Object),
    );
    await waitFor(() => {
      expect(notifications.saveReminderMarkers).toHaveBeenCalledWith(
        'vault-mobile',
        expect.objectContaining({ 'future-r': dueAt }),
      );
    });
    await waitFor(() => {
      const reverify = screen.getByRole('button', {
        name: 'Re-verify',
      }) as HTMLButtonElement;
      expect(reverify.disabled).toBe(false);
    });
    await Promise.resolve();

    // Unrelated snapshot change: same reminders, no reschedule and no duplicate dispatch.
    vi.mocked(api.verifyVault).mockResolvedValue(snapshot);
    const dispatchCallsBefore = dispatch.mock.calls.length;
    await fireEvent.click(screen.getByRole('button', { name: 'Re-verify' }));
    await waitFor(() => {
      expect(dispatch.mock.calls.length).toBeGreaterThan(dispatchCallsBefore);
    });
    expect(sync).toHaveBeenCalledTimes(1);
    const markers = dispatch.mock.calls[dispatch.mock.calls.length - 1]?.[2];
    expect(markers?.['future-r']).toBe(dueAt);
    await waitFor(() => {
      expect(
        (screen.getByRole('button', { name: 'Re-verify' }) as HTMLButtonElement)
          .disabled,
      ).toBe(false);
    });

    // Reminder change: reschedule the updated set.
    const changed = mobileSnapshot({
      reminders: [
        makeReminder({
          id: 'future-r',
          title: 'Pay rent now',
          dueAt: dueAt + 5_000,
        }),
      ],
    });
    vi.mocked(api.verifyVault).mockResolvedValue(changed);
    await fireEvent.click(screen.getByRole('button', { name: 'Re-verify' }));
    await waitFor(() => {
      expect(sync).toHaveBeenCalledTimes(2);
    });
    expect(sync.mock.calls[1][0]).toEqual(changed.reminders);
  });
});
