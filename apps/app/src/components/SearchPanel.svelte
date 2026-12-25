<script lang="ts">
  import { kindLabel } from '../lib/filters';
  import type { EntryView } from '../lib/types';

  let {
    onsearch,
    onselect,
  }: {
    onsearch: (query: string) => Promise<EntryView[]>;
    onselect: (entry: EntryView) => void;
  } = $props();

  let query = $state('');
  let results = $state<EntryView[]>([]);
  let hasSearched = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function handleSearch(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (busy) {
      return;
    }
    const trimmed = query.trim();
    if (trimmed === '') {
      results = [];
      hasSearched = false;
      error = null;
      return;
    }
    busy = true;
    error = null;
    try {
      const found = await onsearch(trimmed);
      results = found;
      hasSearched = true;
    } catch (err) {
      error = messageOf(err);
      results = [];
      hasSearched = false;
    } finally {
      busy = false;
    }
  }
</script>

<section class="search-panel">
  <h2>Search</h2>
  <form class="inline-form" onsubmit={(event) => handleSearch(event)}>
    <input
      type="search"
      aria-label="Search timeline"
      placeholder="Search timeline"
      bind:value={query}
    />
    <button type="submit" class="primary" disabled={busy}>Search</button>
  </form>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  {#if hasSearched && results.length === 0}
    <p class="placeholder">No results.</p>
  {:else if results.length > 0}
    <ul class="entry-list">
      {#each results as entry (entry.id)}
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
              </span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>
