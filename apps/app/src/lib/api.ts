import { invoke } from '@tauri-apps/api/core';
import type {
  EntryView,
  ExportSummary,
  MediaData,
  MediaDraft,
  MobileMediaSource,
  NewEntryInput,
  PlatformInfo,
  ShareExportSummary,
  VaultCopy,
  VaultSnapshot,
} from './types';

export const LAST_VAULT_KEY = 'tenant-evidence:last-vault-path';

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return args === undefined
      ? await invoke<T>(command)
      : await invoke<T>(command, args);
  } catch (err) {
    throw new Error(err instanceof Error ? err.message : String(err));
  }
}

export function createVault(path: string): Promise<VaultSnapshot> {
  return call('create_vault', { path });
}

export function openVault(path: string): Promise<VaultSnapshot> {
  return call('open_vault', { path });
}

export function closeVault(): Promise<void> {
  return call('close_vault');
}

export function verifyVault(): Promise<VaultSnapshot> {
  return call('verify_vault');
}

export function addRoom(name: string): Promise<VaultSnapshot> {
  return call('add_room', { name });
}

export function renameRoom(roomId: string, newName: string): Promise<VaultSnapshot> {
  return call('rename_room', { roomId, newName });
}

export function deleteRoom(roomId: string): Promise<VaultSnapshot> {
  return call('delete_room', { roomId });
}

export function appendEntry(input: NewEntryInput): Promise<VaultSnapshot> {
  return call('append_entry', { input });
}

export function getMedia(sha256: string): Promise<MediaData> {
  return call('get_media', { sha256 });
}

export function inspectMedia(paths: string[]): Promise<MediaDraft[]> {
  return call('inspect_media', { paths });
}

export function searchEntries(query: string): Promise<EntryView[]> {
  return call('search_entries', { query });
}

export function createReminder(
  title: string,
  dueAt: number,
  entryId: string | null,
): Promise<VaultSnapshot> {
  return call('create_reminder', { title, dueAt, entryId });
}

export function updateReminder(
  id: string,
  title: string,
  dueAt: number,
  entryId: string | null,
): Promise<VaultSnapshot> {
  return call('update_reminder', { id, title, dueAt, entryId });
}

export function completeReminder(
  id: string,
  completedAt: number,
): Promise<VaultSnapshot> {
  return call('complete_reminder', { id, completedAt });
}

export function deleteReminder(id: string): Promise<VaultSnapshot> {
  return call('delete_reminder', { id });
}

export function exportEvidencePack(
  exportDate: string,
  parentDir: string,
): Promise<ExportSummary> {
  return call('export_evidence_pack', { exportDate, parentDir });
}

export function platformInfo(): Promise<PlatformInfo> {
  return call('platform_info');
}

export function createLiveVault(): Promise<VaultSnapshot> {
  return call('create_live_vault');
}

export function openLiveVault(): Promise<VaultSnapshot> {
  return call('open_live_vault');
}

export function importLiveVault(): Promise<VaultSnapshot | null> {
  return call('import_live_vault');
}

export function pickMediaSource(source: MobileMediaSource): Promise<string[]> {
  return call('pick_media_source', { source });
}

export function discardIncomingFile(path: string): Promise<void> {
  return call('discard_incoming_file', { path });
}

export function exportVaultCopy(): Promise<VaultCopy> {
  return call('export_vault_copy');
}

export function exportEvidencePackShare(
  exportDate: string,
): Promise<ShareExportSummary> {
  return call('export_evidence_pack_share', { exportDate });
}

export function shareFile(
  path: string,
  mime: string,
  title: string | null = null,
): Promise<void> {
  return call('share_file', { path, mime, title });
}
