export interface VerificationView {
  ok: boolean;
  entriesChecked: number;
  mediaChecked: number;
  chainHead: string;
  failureSeq: number | null;
  failureReason: string | null;
}

export interface RoomView {
  id: string;
  name: string;
  sortOrder: number;
}

export interface MediaView {
  sha256: string;
  mime: string;
  byteLen: number;
  filename: string | null;
  exifCapturedAt: number | null;
}

export interface EntryView {
  seq: number;
  id: string;
  kind: string;
  title: string;
  body: string;
  occurredAt: number | null;
  recordedAt: number;
  room: string | null;
  roomId: string | null;
  supersedesId: string | null;
  prevHash: string;
  entryHash: string;
  media: MediaView[];
}

export interface ReminderView {
  id: string;
  title: string;
  dueAt: number;
  completedAt: number | null;
  entryId: string | null;
}

export type ReminderLink = string | null;

export interface VaultInfo {
  path: string;
  vaultId: string;
  createdAt: number;
  entryCount: number;
  chainHead: string;
  verification: VerificationView;
  readOnly: boolean;
}

export interface VaultSnapshot {
  info: VaultInfo;
  rooms: RoomView[];
  entries: EntryView[];
  entriesError: string | null;
  reminders: ReminderView[];
}

export interface MediaData {
  sha256: string;
  mime: string;
  byteLen: number;
  dataUrl: string;
}

export interface MediaDraft {
  path: string;
  filename: string | null;
  mime: string;
  byteLen: number;
  exifCapturedAt: number | null;
  previewDataUrl: string;
}

export interface NewEntryInput {
  kind: string;
  roomId: string | null;
  title: string;
  body: string;
  occurredAt: number | null;
  supersedesId: string | null;
  mediaPaths: string[];
}

export interface ExportSummary {
  path: string;
  exportDate: string;
  entryCount: number;
  mediaCount: number;
  chainHead: string;
  manifestSha256: string;
}

export interface PlatformInfo {
  platform: string;
  mobile: boolean;
  liveVaultPath: string | null;
  liveVaultExists: boolean;
}

export interface VaultCopy {
  path: string;
  filename: string;
  byteLen: number;
}

export interface ShareExportSummary {
  archivePath: string;
  archiveFilename: string;
  exportDate: string;
  entryCount: number;
  mediaCount: number;
  chainHead: string;
  manifestSha256: string;
}

export type MobileMediaSource = 'camera' | 'gallery';
