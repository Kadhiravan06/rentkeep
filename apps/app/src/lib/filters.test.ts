import { describe, expect, it } from 'vitest';
import { filterEntries } from './filters';
import { makeEntry } from './test-fixtures';

const entries = [
  makeEntry({
    seq: 1,
    title: 'Leaking tap',
    body: 'Kitchen sink drips',
    room: 'Kitchen',
    roomId: 'room-kitchen',
    kind: 'condition',
  }),
  makeEntry({
    seq: 2,
    title: 'Radiator cold',
    body: 'Bedroom heater noisy',
    room: 'Bedroom',
    roomId: 'room-bedroom',
    kind: 'repair_request',
  }),
  makeEntry({
    seq: 3,
    title: 'Emailed landlord',
    body: 'Sent photos of TAP',
    room: null,
    roomId: null,
    kind: 'communication',
  }),
];

describe('filterEntries', () => {
  it('returns all entries for empty filters', () => {
    const result = filterEntries(entries, { roomId: null, kind: null, text: '' });
    expect(result.map((e) => e.seq)).toEqual([1, 2, 3]);
  });

  it('ignores whitespace-only text', () => {
    const result = filterEntries(entries, { roomId: null, kind: null, text: '   ' });
    expect(result.map((e) => e.seq)).toEqual([1, 2, 3]);
  });

  it('filters by room id rather than room snapshot name', () => {
    const result = filterEntries(entries, {
      roomId: 'room-kitchen',
      kind: null,
      text: '',
    });
    expect(result.map((e) => e.seq)).toEqual([1]);
    const byOldName = filterEntries(entries, {
      roomId: 'Kitchen',
      kind: null,
      text: '',
    });
    expect(byOldName).toEqual([]);
  });

  it('filters by exact kind', () => {
    const result = filterEntries(entries, {
      roomId: null,
      kind: 'repair_request',
      text: '',
    });
    expect(result.map((e) => e.seq)).toEqual([2]);
  });

  it('matches text case-insensitively across title, body and room and preserves order', () => {
    expect(
      filterEntries(entries, { roomId: null, kind: null, text: 'TAP' }).map((e) => e.seq),
    ).toEqual([1, 3]);
    expect(
      filterEntries(entries, { roomId: null, kind: null, text: 'noisy' }).map((e) => e.seq),
    ).toEqual([2]);
    expect(
      filterEntries(entries, { roomId: null, kind: null, text: 'bedroom' }).map((e) => e.seq),
    ).toEqual([2]);
    expect(
      filterEntries(entries, { roomId: null, kind: null, text: 'kitchen tap' }),
    ).toEqual([]);
  });

  it('combines room, kind and text filters', () => {
    const result = filterEntries(entries, {
      roomId: 'room-kitchen',
      kind: 'condition',
      text: 'sink',
    });
    expect(result.map((e) => e.seq)).toEqual([1]);
    expect(
      filterEntries(entries, {
        roomId: 'room-kitchen',
        kind: 'note',
        text: '',
      }),
    ).toEqual([]);
  });
});
