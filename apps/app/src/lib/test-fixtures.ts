import type {
  EntryView,
  MediaView,
  PlatformInfo,
  ReminderView,
  RoomView,
  VaultInfo,
  VaultSnapshot,
  VerificationView,
} from './types';

export const ZERO_HASH = '0'.repeat(64);
export const SAMPLE_HASH = 'ab'.repeat(32);

export function makeVerification(overrides: Partial<VerificationView> = {}): VerificationView {
  return {
    ok: true,
    entriesChecked: 0,
    mediaChecked: 0,
    chainHead: ZERO_HASH,
    failureSeq: null,
    failureReason: null,
    ...overrides,
  };
}

export function makeRoom(overrides: Partial<RoomView> = {}): RoomView {
  return {
    id: 'room-1',
    name: 'Kitchen',
    sortOrder: 0,
    ...overrides,
  };
}

export function makeMedia(overrides: Partial<MediaView> = {}): MediaView {
  return {
    sha256: '11'.repeat(32),
    mime: 'image/jpeg',
    byteLen: 7,
    filename: 'photo.jpg',
    exifCapturedAt: null,
    ...overrides,
  };
}

export function makeEntry(overrides: Partial<EntryView> = {}): EntryView {
  return {
    seq: 1,
    id: 'entry-1',
    kind: 'condition',
    title: 'Leaking tap',
    body: 'Kitchen tap drips',
    occurredAt: null,
    recordedAt: 1_700_000_000_000,
    room: 'Kitchen',
    roomId: 'room-1',
    supersedesId: null,
    prevHash: ZERO_HASH,
    entryHash: SAMPLE_HASH,
    media: [],
    ...overrides,
  };
}

export function makeReminder(overrides: Partial<ReminderView> = {}): ReminderView {
  return {
    id: 'reminder-1',
    title: 'Call landlord',
    dueAt: 1_700_000_100_000,
    completedAt: null,
    entryId: null,
    ...overrides,
  };
}

export function makeVaultInfo(overrides: Partial<VaultInfo> = {}): VaultInfo {
  return {
    path: '/tmp/vault.sqlite3',
    vaultId: 'vault-1111',
    createdAt: 1_700_000_000_000,
    entryCount: 0,
    chainHead: ZERO_HASH,
    verification: makeVerification(),
    readOnly: false,
    ...overrides,
  };
}

export function makeSnapshot(
  overrides: Partial<Omit<VaultSnapshot, 'info'>> & { info?: Partial<VaultInfo> } = {},
): VaultSnapshot {
  const { info: infoOverride, ...rest } = overrides;
  return {
    info: makeVaultInfo(infoOverride),
    rooms: [],
    entries: [],
    entriesError: null,
    reminders: [],
    ...rest,
  };
}

export function makePlatformInfo(
  overrides: Partial<PlatformInfo> = {},
): PlatformInfo {
  return {
    platform: 'desktop',
    mobile: false,
    liveVaultPath: null,
    liveVaultExists: false,
    ...overrides,
  };
}
