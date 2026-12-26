<script lang="ts">
  let {
    busy,
    error,
    mobile = false,
    liveVaultExists = false,
    onopen,
    oncreate,
    onimport = () => {},
  }: {
    busy: boolean;
    error: string | null;
    mobile?: boolean;
    liveVaultExists?: boolean;
    onopen: () => void;
    oncreate: () => void;
    onimport?: () => void;
  } = $props();
</script>

<section class="gate">
  <h1>tenant-evidence</h1>
  <p class="subtitle">A local-first tamper-evident evidence record for renters.</p>
  <p class="disclaimer">
    Entries are stored locally in a hash-chained vault you own. This is not legal advice.
  </p>
  {#if mobile}
    <div class="gate-actions">
      {#if !liveVaultExists}
        <button type="button" onclick={() => oncreate()} disabled={busy}>
          Create live vault
        </button>
      {:else}
        <button type="button" onclick={() => onopen()} disabled={busy}>
          Open live vault
        </button>
      {/if}
      <button type="button" onclick={() => onimport()} disabled={busy}>
        Import vault file
      </button>
    </div>
    <p class="one-writer-hint">
      The live vault stays in this app's private storage. Edit the vault on one device at
      a time; moving it to another device uses an explicit export vault copy then import
      vault copy. Separate copies are never merged.
    </p>
    <p class="export-hint">
      Importing a vault file replaces the current live vault after confirmation. Photos
      are copied unchanged and may contain embedded EXIF/GPS metadata.
    </p>
  {:else}
    <div class="gate-actions">
      <button type="button" onclick={() => onopen()} disabled={busy}>Open vault</button>
      <button type="button" onclick={() => oncreate()} disabled={busy}>Create vault</button>
    </div>
  {/if}
  {#if busy}
    <p class="notice" role="status">Working…</p>
  {/if}
  {#if error}
    <div class="error" role="alert">{error}</div>
  {/if}
</section>
