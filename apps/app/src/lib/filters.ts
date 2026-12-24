import type { EntryView } from './types';

export interface TimelineFilter {
  roomId: string | null;
  kind: string | null;
  text: string;
}

export const ENTRY_KINDS = [
  'condition',
  'repair_request',
  'communication',
  'note',
] as const;

export const KIND_LABELS: Record<string, string> = {
  condition: 'Condition',
  repair_request: 'Repair request',
  communication: 'Communication',
  note: 'Note',
};

export function kindLabel(kind: string): string {
  return KIND_LABELS[kind] ?? kind;
}

export function filterEntries(entries: EntryView[], filter: TimelineFilter): EntryView[] {
  const text = filter.text.trim().toLowerCase();
  return entries.filter((entry) => {
    if (filter.roomId !== null && entry.roomId !== filter.roomId) {
      return false;
    }
    if (filter.kind !== null && entry.kind !== filter.kind) {
      return false;
    }
    if (text.length > 0) {
      const haystack = `${entry.title}\n${entry.body}\n${entry.room ?? ''}`.toLowerCase();
      if (!haystack.includes(text)) {
        return false;
      }
    }
    return true;
  });
}
