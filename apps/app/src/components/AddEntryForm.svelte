<script lang="ts">
  import { inspectMedia, pickMediaSource } from '../lib/api';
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

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function handlePickPhotos(source?: MobileMediaSource): Promise<void> {
    if (picking) {
      return;
    }
    picking = true;
    error = null;
    try {
      const paths = source
        ? await pickMediaSource(source)
        : await pickMediaPaths();
      if (paths.length === 0) {
        return;
      }
      const inspected = await inspectMedia(paths);
      const seen = new Set(drafts.map((d) => d.path));
      const fresh = inspected.filter((d) => {
        if (seen.has(d.path)) {
          return false;
        }
        seen.add(d.path);
        return true;
      });
      drafts = [...drafts, ...fresh];
      if (occurredAt.trim() === '') {
        const withExif = drafts.find((d) => d.exifCapturedAt !== null);
        if (withExif && withExif.exifCapturedAt !== null) {
          occurredAt = msToDatetimeLocal(withExif.exifCapturedAt);
          exifNote = true;
        }
      }
    } catch (err) {
      error = messageOf(err);
    } finally {
      picking = false;
    }
  }

  function removeDraft(path: string): void {
    drafts = drafts.filter((d) => d.path !== path);
  }

  async function handleSubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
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
      await onsubmit({
        kind,
        roomId: room || null,
        title: trimmedTitle,
        body,
        occurredAt: occurred,
        supersedesId: supersedes || null,
        mediaPaths: drafts.map((d) => d.path),
      });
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
                disabled={readOnly}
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
    <button type="submit" class="primary" disabled={readOnly || busy}>Save entry</button>
    <button type="button" onclick={() => oncancel()} disabled={busy}>Cancel</button>
  </div>
</form>
