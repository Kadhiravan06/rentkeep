<script lang="ts">
  import { onDestroy } from 'svelte';
  import { discardIncomingFile, inspectMedia, pickMediaSource } from '../lib/api';
  import { pickMediaPaths } from '../lib/dialogs';
  import { ENTRY_KINDS, kindLabel } from '../lib/filters';
  import { datetimeLocalToMs, formatBytes, msToDatetimeLocal } from '../lib/time';
  import type {
    EntryView,
    MediaDraft,
    MobileMediaSource,
    NewEntryInput,
    RoomView,
  } from '../lib/types';

  let {
    rooms,
    entries,
    readOnly,
    mobile = false,
    onsubmit,
    oncancel,
  }: {
    rooms: RoomView[];
    entries: EntryView[];
    readOnly: boolean;
    mobile?: boolean;
    onsubmit: (input: NewEntryInput) => Promise<void> | void;
    oncancel: () => void;
  } = $props();

  let kind = $state('condition');
  let room = $state('');
  let title = $state('');
  let body = $state('');
  let occurredAt = $state('');
  let supersedes = $state('');
  let drafts = $state<MediaDraft[]>([]);
  let exifNote = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let picking = $state(false);
  let destroyed = false;

  const MAX_ENTRY_PHOTOS = 20;

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function discardPaths(paths: string[]): void {
    if (!mobile) {
      return;
    }
    for (const path of paths) {
      void Promise.resolve(discardIncomingFile(path)).catch(() => {
        // best-effort cleanup of app-cache drafts
      });
    }
  }

  function discardUnusedPicked(paths: string[]): void {
    const existing = new Set(drafts.map((draft) => draft.path));
    discardPaths(paths.filter((path) => !existing.has(path)));
  }

  async function handlePickPhotos(source?: MobileMediaSource): Promise<void> {
    if (picking || readOnly) {
      return;
    }
    picking = true;
    error = null;
    let picked: string[] = [];
    try {
      picked = source
        ? await pickMediaSource(source)
        : await pickMediaPaths();
      if (picked.length === 0) {
        return;
      }
      if (destroyed) {
        discardUnusedPicked(picked);
        return;
      }
      const inspected = await inspectMedia(picked);
      if (destroyed) {
        discardUnusedPicked(picked);
        return;
      }
      const seen = new Set(drafts.map((d) => d.path));
      const fresh = inspected.filter((d) => {
        if (seen.has(d.path)) {
          return false;
        }
        seen.add(d.path);
        return true;
      });
      if (drafts.length + fresh.length > MAX_ENTRY_PHOTOS) {
        discardUnusedPicked(picked);
        error = `A maximum of ${MAX_ENTRY_PHOTOS} photos can be attached to one entry.`;
        return;
      }
      drafts = [...drafts, ...fresh];
      if (occurredAt.trim() === '') {
        const withExif = drafts.find((d) => d.exifCapturedAt !== null);
        if (withExif && withExif.exifCapturedAt !== null) {
          occurredAt = msToDatetimeLocal(withExif.exifCapturedAt);
          exifNote = true;
        }
      }
    } catch (err) {
      discardUnusedPicked(picked);
      error = messageOf(err);
    } finally {
      if (!destroyed) {
        picking = false;
      }
    }
  }

  function removeDraft(path: string): void {
    drafts = drafts.filter((d) => d.path !== path);
    discardPaths([path]);
  }

  function handleCancel(): void {
    if (busy || picking) {
      return;
    }
    const paths = drafts.map((d) => d.path);
    drafts = [];
    discardPaths(paths);
    oncancel();
  }

  onDestroy(() => {
    destroyed = true;
    discardPaths(drafts.map((d) => d.path));
  });

  async function handleSubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (busy || picking || readOnly) {
      return;
    }
    error = null;
    const trimmedTitle = title.trim();
    if (trimmedTitle === '') {
      error = 'Title is required.';
      return;
    }
    let occurred: number | null = null;
    if (occurredAt.trim() !== '') {
      occurred = datetimeLocalToMs(occurredAt);
      if (occurred === null) {
        error = 'Occurred at is not a valid date and time.';
        return;
      }
    }
    busy = true;
    try {
      const paths = drafts.map((d) => d.path);
      await onsubmit({
        kind,
        roomId: room || null,
        title: trimmedTitle,
        body,
        occurredAt: occurred,
        supersedesId: supersedes || null,
        mediaPaths: paths,
      });
      drafts = [];
      discardPaths(paths);
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }
</script>

<form class="entry-form" onsubmit={(event) => handleSubmit(event)}>
  <h2>Add entry</h2>
  {#if readOnly}
    <p class="banner banner-fail" role="alert">
      The vault is read-only after a verification failure. Adding entries is blocked.
    </p>
  {/if}

  <div class="form-grid">
    <label>
      <span class="field-label">Kind</span>
      <select bind:value={kind} disabled={readOnly}>
        {#each ENTRY_KINDS as entryKind}
          <option value={entryKind}>{kindLabel(entryKind)}</option>
        {/each}
      </select>
    </label>
    <label>
      <span class="field-label">Room</span>
      <select bind:value={room} disabled={readOnly}>
        <option value="">No room</option>
        {#each rooms as r (r.id)}
          <option value={r.id}>{r.name}</option>
        {/each}
      </select>
    </label>
    <label class="span-2">
      <span class="field-label">Title</span>
      <input type="text" bind:value={title} disabled={readOnly} />
    </label>
    <label class="span-2">
      <span class="field-label">Body</span>
      <textarea rows="4" bind:value={body} disabled={readOnly}></textarea>
    </label>
    <label>
      <span class="field-label">Occurred at</span>
      <input type="datetime-local" bind:value={occurredAt} disabled={readOnly} />
    </label>
    <label>
      <span class="field-label">Supersedes</span>
      <select bind:value={supersedes} disabled={readOnly}>
        <option value="">None</option>
        {#each entries as prior (prior.id)}
          <option value={prior.id}>#{prior.seq}: {prior.title}</option>
        {/each}
      </select>
    </label>
  </div>

  {#if exifNote}
    <p class="exif-note">Capture time prefilled from photo EXIF (camera time has no timezone; treated as UTC and converted to your local time); edit if needed.</p>
  {/if}

  <div class="photo-picker">
    <h3>Photos</h3>
    {#if mobile}
      <div class="photo-source-actions">
        <button
          type="button"
          onclick={() => handlePickPhotos('camera')}
          disabled={readOnly || picking}
        >
          Take photo
        </button>
        <button
          type="button"
          onclick={() => handlePickPhotos('gallery')}
          disabled={readOnly || picking}
        >
          Add photos
        </button>
      </div>
    {:else}
      <button
        type="button"
        onclick={() => handlePickPhotos()}
        disabled={readOnly || picking}
      >
        Add photos
      </button>
    {/if}
    {#if drafts.length > 0}
      <ul class="draft-photos">
        {#each drafts as draft (draft.path)}
          <li class="draft-photo">
            <img src={draft.previewDataUrl} alt={draft.filename ?? 'Selected photo'} />
            <div class="photo-meta">
              <strong>{draft.filename ?? draft.path}</strong>
              <span>{formatBytes(draft.byteLen)}</span>
              <button
                type="button"
                aria-label={`Remove ${draft.filename ?? draft.path}`}
                onclick={() => removeDraft(draft.path)}
                disabled={readOnly || busy || picking}
              >
                Remove
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  <div class="form-actions">
    <button type="submit" class="primary" disabled={readOnly || busy || picking}>Save entry</button>
    <button type="button" onclick={() => handleCancel()} disabled={busy || picking}>Cancel</button>
  </div>
</form>
