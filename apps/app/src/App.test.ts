import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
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
}));

import * as api from './lib/api';
import * as dialogs from './lib/dialogs';
import * as notifications from './lib/notifications';
import { LAST_VAULT_KEY } from './lib/api';
import { makeReminder, makeSnapshot, makeVerification } from './lib/test-fixtures';
import { datetimeLocalToMs } from './lib/time';

const openVault = vi.mocked(api.openVault);
const createVault = vi.mocked(api.createVault);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(notifications.dispatchDueReminders).mockResolvedValue([]);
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
