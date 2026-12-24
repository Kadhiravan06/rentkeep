<script lang="ts">
  import type { RoomView } from '../lib/types';

  let {
    rooms,
    readOnly,
    onadd,
    onrename,
    ondelete,
  }: {
    rooms: RoomView[];
    readOnly: boolean;
    onadd: (name: string) => Promise<void> | void;
    onrename: (id: string, name: string) => Promise<void> | void;
    ondelete: (id: string) => Promise<void> | void;
  } = $props();

  let newName = $state('');
  let editingId = $state<string | null>(null);
  let renameValue = $state('');
  let error = $state<string | null>(null);

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function handleAdd(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (readOnly) {
      return;
    }
    const trimmed = newName.trim();
    if (trimmed === '') {
      return;
    }
    error = null;
    try {
      await onadd(trimmed);
      newName = '';
    } catch (err) {
      error = messageOf(err);
    }
  }

  function startRename(room: RoomView): void {
    if (readOnly) {
      return;
    }
    error = null;
    editingId = room.id;
    renameValue = room.name;
  }

  async function saveRename(id: string): Promise<void> {
    if (readOnly) {
      return;
    }
    const trimmed = renameValue.trim();
    if (trimmed === '') {
      error = 'Room name is required.';
      return;
    }
    error = null;
    try {
      await onrename(id, trimmed);
      editingId = null;
    } catch (err) {
      error = messageOf(err);
    }
  }

  function cancelRename(): void {
    editingId = null;
  }

  async function handleDelete(id: string): Promise<void> {
    if (readOnly) {
      return;
    }
    error = null;
    try {
      await ondelete(id);
      if (editingId === id) {
        editingId = null;
      }
    } catch (err) {
      error = messageOf(err);
    }
  }
</script>

<section class="rooms-panel">
  <h2>Rooms</h2>
  <form class="inline-form" onsubmit={(event) => handleAdd(event)}>
    <input
      type="text"
      aria-label="New room name"
      placeholder="New room name"
      bind:value={newName}
      disabled={readOnly}
    />
    <button
      type="submit"
      class="primary"
      disabled={readOnly}
      title={readOnly ? 'Verification failed' : undefined}
    >
      Add room
    </button>
  </form>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  {#if rooms.length === 0}
    <p class="placeholder">No rooms yet.</p>
  {:else}
    <ul class="room-list">
      {#each rooms as room (room.id)}
        <li class="room-row">
          {#if editingId === room.id}
            <input
              type="text"
              aria-label="Rename room"
              bind:value={renameValue}
              disabled={readOnly}
            />
            <div class="row-actions">
              <button
                type="button"
                class="primary"
                onclick={() => saveRename(room.id)}
                disabled={readOnly}
                title={readOnly ? 'Verification failed' : undefined}
              >
                Save
              </button>
              <button type="button" onclick={() => cancelRename()}>Cancel</button>
            </div>
          {:else}
            <span class="room-name">{room.name}</span>
            <div class="row-actions">
              <button
                type="button"
                onclick={() => startRename(room)}
                disabled={readOnly}
                title={readOnly ? 'Verification failed' : undefined}
              >
                Rename
              </button>
              <button
                type="button"
                onclick={() => handleDelete(room.id)}
                disabled={readOnly}
                title={readOnly ? 'Verification failed' : undefined}
              >
                Delete
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>
