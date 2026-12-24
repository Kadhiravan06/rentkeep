<script lang="ts">
  import type { EntryView, RoomView } from '../lib/types';
  import { ENTRY_KINDS, filterEntries, kindLabel } from '../lib/filters';
  import { formatTimestamp } from '../lib/time';

  let {
    entries,
    rooms,
    readOnly,
    onselect,
    onadd,
  }: {
    entries: EntryView[];
    rooms: RoomView[];
    readOnly: boolean;
    onselect: (entry: EntryView) => void;
    onadd: () => void;
  } = $props();

  let roomFilter = $state('');
  let kindFilter = $state('');
  let textFilter = $state('');

  const filtered = $derived(
    filterEntries(entries, {
      roomId: roomFilter || null,
      kind: kindFilter || null,
      text: textFilter,
    }),
  );
</script>

<div class="timeline">
  <div class="timeline-toolbar">
    <div class="filters">
      <label>
        <span class="field-label">Room</span>
        <select aria-label="Room" bind:value={roomFilter}>
          <option value="">All rooms</option>
          {#each rooms as room (room.id)}
            <option value={room.id}>{room.name}</option>
          {/each}
        </select>
      </label>
      <label>
        <span class="field-label">Kind</span>
        <select aria-label="Kind" bind:value={kindFilter}>
          <option value="">All kinds</option>
          {#each ENTRY_KINDS as kind}
            <option value={kind}>{kindLabel(kind)}</option>
          {/each}
        </select>
      </label>
      <label class="grow">
        <span class="field-label">Text</span>
        <input
          type="search"
          aria-label="Filter timeline"
          placeholder="Filter timeline"
          bind:value={textFilter}
        />
      </label>
    </div>
    <button
      type="button"
      class="primary"
      onclick={() => {
        if (!readOnly) {
          onadd();
        }
      }}
      disabled={readOnly}
      title={readOnly ? 'Verification failed' : undefined}
    >
      Add entry
    </button>
  </div>

  {#if filtered.length === 0}
    <p class="placeholder">No entries match.</p>
  {:else}
    <ul class="entry-list">
      {#each filtered as entry (entry.id)}
        <li>
          <button type="button" class="entry-row" onclick={() => onselect(entry)}>
            <span class="entry-seq">#{entry.seq}</span>
            <span class="entry-main">
              <span class="entry-title-row">
                <span class="entry-title">{entry.title}</span>
                <span class="kind-badge">{kindLabel(entry.kind)}</span>
              </span>
              <span class="entry-meta">
                <span>{entry.room ?? 'No room'}</span>
                <span>{formatTimestamp(entry.recordedAt)}</span>
                <span>{entry.media.length} photos</span>
                <code class="short-hash">{entry.entryHash.slice(0, 12)}</code>
              </span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>
