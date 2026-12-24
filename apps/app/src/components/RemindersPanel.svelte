<script lang="ts">
  import { datetimeLocalToMs, formatTimestamp, msToDatetimeLocal } from '../lib/time';
  import type { EntryView, ReminderView } from '../lib/types';

  let {
    reminders,
    entries,
    readOnly,
    oncreate,
    onupdate,
    oncomplete,
    ondelete,
  }: {
    reminders: ReminderView[];
    entries: EntryView[];
    readOnly: boolean;
    oncreate: (title: string, dueAt: number, entryId: string | null) => Promise<void> | void;
    onupdate: (
      id: string,
      title: string,
      dueAt: number,
      entryId: string | null,
    ) => Promise<void> | void;
    oncomplete: (id: string) => Promise<void> | void;
    ondelete: (id: string) => Promise<void> | void;
  } = $props();

  let title = $state('');
  let dueAt = $state('');
  let entryId = $state('');
  let editingId = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function resetForm(): void {
    title = '';
    dueAt = '';
    entryId = '';
    editingId = null;
  }

  async function handleSubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (readOnly) {
      return;
    }
    const trimmed = title.trim();
    if (trimmed === '') {
      error = 'Title is required.';
      return;
    }
    const due = datetimeLocalToMs(dueAt);
    if (due === null) {
      error = 'Due at is required and must be a valid date and time.';
      return;
    }
    error = null;
    busy = true;
    try {
      if (editingId !== null) {
        await onupdate(editingId, trimmed, due, entryId || null);
      } else {
        await oncreate(trimmed, due, entryId || null);
      }
      resetForm();
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  function startEdit(reminder: ReminderView): void {
    if (readOnly) {
      return;
    }
    error = null;
    editingId = reminder.id;
    title = reminder.title;
    dueAt = msToDatetimeLocal(reminder.dueAt);
    entryId = reminder.entryId ?? '';
  }

  function cancelEdit(): void {
    error = null;
    resetForm();
  }

  async function handleComplete(id: string): Promise<void> {
    if (readOnly) {
      return;
    }
    error = null;
    try {
      await oncomplete(id);
    } catch (err) {
      error = messageOf(err);
    }
  }

  async function handleDelete(id: string): Promise<void> {
    if (readOnly) {
      return;
    }
    error = null;
    try {
      await ondelete(id);
      if (editingId === id) {
        resetForm();
      }
    } catch (err) {
      error = messageOf(err);
    }
  }
</script>

<section class="reminders-panel">
  <h2>Reminders</h2>

  {#if readOnly}
    <p class="exif-note">Verification failed: reminders are read-only.</p>
  {/if}

  <form class="reminder-form" onsubmit={(event) => handleSubmit(event)}>
    <label>
      <span class="field-label">Title</span>
      <input type="text" bind:value={title} disabled={readOnly} />
    </label>
    <label>
      <span class="field-label">Due at</span>
      <input type="datetime-local" bind:value={dueAt} disabled={readOnly} />
    </label>
    <label>
      <span class="field-label">Link to entry</span>
      <select bind:value={entryId} disabled={readOnly}>
        <option value="">None</option>
        {#each entries as entry (entry.id)}
          <option value={entry.id}>#{entry.seq} {entry.title}</option>
        {/each}
      </select>
    </label>
    <div class="form-actions">
      <button type="submit" class="primary" disabled={readOnly || busy}>
        {editingId === null ? 'Add reminder' : 'Save changes'}
      </button>
      {#if editingId !== null}
        <button type="button" onclick={() => cancelEdit()}>Cancel edit</button>
      {/if}
    </div>
  </form>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  {#if reminders.length === 0}
    <p class="placeholder">No reminders yet.</p>
  {:else}
    <ul class="reminder-list">
      {#each reminders as reminder (reminder.id)}
        <li class="reminder-row">
          <div class="reminder-main">
            <strong class="reminder-title">{reminder.title}</strong>
            <span class="reminder-meta">Due {formatTimestamp(reminder.dueAt)}</span>
            {#if reminder.completedAt !== null}
              <span class="reminder-meta">
                Completed {formatTimestamp(reminder.completedAt)}
              </span>
            {:else}
              <span class="reminder-meta">Pending</span>
            {/if}
            {#if reminder.entryId}
              <span class="reminder-meta">
                Linked entry <code>{reminder.entryId.slice(0, 8)}</code>
              </span>
            {/if}
          </div>
          <div class="row-actions">
            {#if reminder.completedAt === null}
              <button
                type="button"
                onclick={() => handleComplete(reminder.id)}
                disabled={readOnly}
              >
                Complete
              </button>
            {/if}
            <button
              type="button"
              onclick={() => startEdit(reminder)}
              disabled={readOnly}
            >
              Edit
            </button>
            <button
              type="button"
              onclick={() => handleDelete(reminder.id)}
              disabled={readOnly}
            >
              Delete
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>
