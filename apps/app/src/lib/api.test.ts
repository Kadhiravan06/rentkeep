import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { invoke } from '@tauri-apps/api/core';
import * as api from './api';

const mockInvoke = vi.mocked(invoke);

describe('api client', () => {
  beforeEach(() => {
    vi.resetAllMocks();
    mockInvoke.mockResolvedValue({} as never);
  });

  it('sends commands with camelCase arguments', async () => {
    await api.createVault('/x');
    expect(mockInvoke).toHaveBeenCalledWith('create_vault', { path: '/x' });
    mockInvoke.mockClear();

    await api.renameRoom('r1', 'Kitchen');
    expect(mockInvoke).toHaveBeenCalledWith('rename_room', {
      roomId: 'r1',
      newName: 'Kitchen',
    });
    mockInvoke.mockClear();

    const input = {
      kind: 'note',
      roomId: null,
      title: 't',
      body: 'b',
      occurredAt: null,
      supersedesId: null,
      mediaPaths: [],
    };
    await api.appendEntry(input);
    expect(mockInvoke).toHaveBeenCalledWith('append_entry', { input });
    mockInvoke.mockClear();

    await api.updateReminder('id', 't', 5, 'e');
    expect(mockInvoke).toHaveBeenCalledWith('update_reminder', {
      id: 'id',
      title: 't',
      dueAt: 5,
      entryId: 'e',
    });
  });

  it('exposes every backend command wrapper', async () => {
    await api.openVault('/v');
    expect(mockInvoke).toHaveBeenCalledWith('open_vault', { path: '/v' });
    mockInvoke.mockClear();

    await api.closeVault();
    expect(mockInvoke).toHaveBeenCalledWith('close_vault');
    mockInvoke.mockClear();

    await api.verifyVault();
    expect(mockInvoke).toHaveBeenCalledWith('verify_vault');
    mockInvoke.mockClear();

    await api.addRoom('Kitchen');
    expect(mockInvoke).toHaveBeenCalledWith('add_room', { name: 'Kitchen' });
    mockInvoke.mockClear();

    await api.deleteRoom('r1');
    expect(mockInvoke).toHaveBeenCalledWith('delete_room', { roomId: 'r1' });
    mockInvoke.mockClear();

    await api.getMedia('abc');
    expect(mockInvoke).toHaveBeenCalledWith('get_media', { sha256: 'abc' });
    mockInvoke.mockClear();

    await api.inspectMedia(['/a.jpg', '/b.png']);
    expect(mockInvoke).toHaveBeenCalledWith('inspect_media', {
      paths: ['/a.jpg', '/b.png'],
    });
    mockInvoke.mockClear();

    await api.searchEntries('tap');
    expect(mockInvoke).toHaveBeenCalledWith('search_entries', { query: 'tap' });
    mockInvoke.mockClear();

    await api.createReminder('Call', 10, 'e1');
    expect(mockInvoke).toHaveBeenCalledWith('create_reminder', {
      title: 'Call',
      dueAt: 10,
      entryId: 'e1',
    });
    mockInvoke.mockClear();

    await api.completeReminder('id', 20);
    expect(mockInvoke).toHaveBeenCalledWith('complete_reminder', {
      id: 'id',
      completedAt: 20,
    });
    mockInvoke.mockClear();

    await api.deleteReminder('id');
    expect(mockInvoke).toHaveBeenCalledWith('delete_reminder', { id: 'id' });
    mockInvoke.mockClear();

    await api.exportEvidencePack('2026-12-25', '/tmp/exports');
    expect(mockInvoke).toHaveBeenCalledWith('export_evidence_pack', {
      exportDate: '2026-12-25',
      parentDir: '/tmp/exports',
    });
    mockInvoke.mockClear();
  });

  it('exposes mobile platform, live-vault, capture and share wrappers', async () => {
    await api.platformInfo();
    expect(mockInvoke).toHaveBeenCalledWith('platform_info');
    mockInvoke.mockClear();

    await api.createLiveVault();
    expect(mockInvoke).toHaveBeenCalledWith('create_live_vault');
    mockInvoke.mockClear();

    await api.openLiveVault();
    expect(mockInvoke).toHaveBeenCalledWith('open_live_vault');
    mockInvoke.mockClear();

    await api.importLiveVault();
    expect(mockInvoke).toHaveBeenCalledWith('import_live_vault');
    mockInvoke.mockClear();

    await api.pickMediaSource('camera');
    expect(mockInvoke).toHaveBeenCalledWith('pick_media_source', {
      source: 'camera',
    });
    mockInvoke.mockClear();

    await api.pickMediaSource('gallery');
    expect(mockInvoke).toHaveBeenCalledWith('pick_media_source', {
      source: 'gallery',
    });
    mockInvoke.mockClear();

    await api.discardIncomingFile('/cache/incoming/1/a.jpg');
    expect(mockInvoke).toHaveBeenCalledWith('discard_incoming_file', {
      path: '/cache/incoming/1/a.jpg',
    });
    mockInvoke.mockClear();

    await api.exportVaultCopy();
    expect(mockInvoke).toHaveBeenCalledWith('export_vault_copy');
    mockInvoke.mockClear();

    await api.exportEvidencePackShare('2026-12-25');
    expect(mockInvoke).toHaveBeenCalledWith('export_evidence_pack_share', {
      exportDate: '2026-12-25',
    });
    mockInvoke.mockClear();

    await api.shareFile('/cache/share/pack.zip', 'application/zip', 'Evidence pack');
    expect(mockInvoke).toHaveBeenCalledWith('share_file', {
      path: '/cache/share/pack.zip',
      mime: 'application/zip',
      title: 'Evidence pack',
    });
    mockInvoke.mockClear();

    await api.shareFile('/cache/share/pack.zip', 'application/zip');
    expect(mockInvoke).toHaveBeenCalledWith('share_file', {
      path: '/cache/share/pack.zip',
      mime: 'application/zip',
      title: null,
    });
  });

  it('wraps rejected invoke errors as Error with a clean message', async () => {
    mockInvoke.mockRejectedValue('vault is read-only');
    await expect(api.createVault('/x')).rejects.toThrow('vault is read-only');

    mockInvoke.mockRejectedValue(new Error('boom'));
    await expect(api.verifyVault()).rejects.toThrow('boom');
  });
});
