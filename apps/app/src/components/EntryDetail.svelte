<script lang="ts">
  import { getMedia } from '../lib/api';
  import { kindLabel } from '../lib/filters';
  import { formatBytes, formatTimestamp, formatUtcTimestamp } from '../lib/time';
  import type { EntryView } from '../lib/types';

  let { entry, onclose }: { entry: EntryView; onclose: () => void } = $props();

  interface PhotoState {
    status: 'loading' | 'loaded' | 'error';
    dataUrl?: string;
    message?: string;
  }

  let photos = $state.raw<Record<string, PhotoState>>({});
  let generation = 0;
  const photoItems = $derived(
    entry.media.map((media) => ({ media, state: photos[media.sha256] })),
  );

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  $effect(() => {
    const current = entry;
    const token = ++generation;
    const loading: Record<string, PhotoState> = {};
    for (const media of current.media) {
      loading[media.sha256] = { status: 'loading' };
      getMedia(media.sha256)
        .then((data) => {
          if (token !== generation) {
            return;
          }
          photos = {
            ...photos,
            [media.sha256]: { status: 'loaded', dataUrl: data.dataUrl },
          };
        })
        .catch((err: unknown) => {
          if (token !== generation) {
            return;
          }
          photos = {
            ...photos,
            [media.sha256]: { status: 'error', message: messageOf(err) },
          };
        });
    }
    photos = loading;
    return () => {
      if (generation === token) {
        generation++;
      }
    };
  });
</script>

<section class="entry-detail">
  <header class="detail-header">
    <div>
      <h2>{entry.title}</h2>
      <p class="entry-meta">
        <span class="kind-badge">{kindLabel(entry.kind)}</span>
        <span>#{entry.seq}</span>
        <span>{entry.room ?? 'No room'}</span>
      </p>
    </div>
    <button type="button" onclick={() => onclose()}>Close detail</button>
  </header>

  {#if entry.body}
    <p class="entry-body">{entry.body}</p>
  {/if}

  <dl class="detail-fields">
    <div>
      <dt>Recorded</dt>
      <dd>{formatTimestamp(entry.recordedAt)}</dd>
    </div>
    {#if entry.occurredAt !== null}
      <div>
        <dt>Occurred</dt>
        <dd>{formatTimestamp(entry.occurredAt)}</dd>
      </div>
    {/if}
    {#if entry.supersedesId}
      <div>
        <dt>Supersedes</dt>
        <dd><code>{entry.supersedesId}</code></dd>
      </div>
    {/if}
    <div>
      <dt>Previous hash</dt>
      <dd><code class="hash">{entry.prevHash}</code></dd>
    </div>
    <div>
      <dt>Entry hash</dt>
      <dd><code class="hash">{entry.entryHash}</code></dd>
    </div>
  </dl>

  {#if entry.media.length > 0}
    <h3>Photos</h3>
    <ul class="photo-list">
      {#each photoItems as { media, state } (media.sha256)}
        <li class="photo-card">
          {#if state?.status === 'loaded' && state.dataUrl}
            <img src={state.dataUrl} alt={media.filename ?? 'Entry photo'} />
          {:else if state?.status === 'error'}
            <p class="error">Photo failed to load: {state.message}</p>
          {:else}
            <p class="placeholder">Loading photo…</p>
          {/if}
          <div class="photo-meta">
            <strong>{media.filename ?? 'Entry photo'}</strong>
            <span>{formatBytes(media.byteLen)}</span>
            <code class="hash">{media.sha256}</code>
            {#if media.exifCapturedAt !== null}
              <span>EXIF capture hint (camera time treated as UTC): {formatUtcTimestamp(media.exifCapturedAt)}</span>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>
