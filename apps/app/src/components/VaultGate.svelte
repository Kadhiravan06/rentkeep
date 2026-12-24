<script lang="ts">
  let {
    busy,
    error,
    onopen,
    oncreate,
  }: {
    busy: boolean;
    error: string | null;
    onopen: () => void;
    oncreate: () => void;
  } = $props();
</script>

<section class="gate">
  <h1>tenant-evidence</h1>
  <p class="subtitle">A local-first tamper-evident evidence record for renters.</p>
  <p class="disclaimer">
    Entries are stored locally in a hash-chained vault you own. This is not legal advice.
  </p>
  <div class="gate-actions">
    <button type="button" onclick={() => onopen()} disabled={busy}>Open vault</button>
    <button type="button" onclick={() => oncreate()} disabled={busy}>Create vault</button>
  </div>
  {#if busy}
    <p class="notice" role="status">Working…</p>
  {/if}
  {#if error}
    <div class="error" role="alert">{error}</div>
  {/if}
</section>
