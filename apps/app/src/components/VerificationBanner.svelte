<script lang="ts">
  import type { VerificationView } from '../lib/types';

  let {
    verification,
    onrecheck,
  }: { verification: VerificationView; onrecheck: () => void } = $props();
</script>

{#if verification.ok}
  <p class="banner banner-ok" role="status">
    Verification passed: {verification.entriesChecked} entries, {verification.mediaChecked} media
    checked.
  </p>
{:else}
  <div class="banner banner-fail" role="alert">
    {#if verification.failureSeq === null || verification.failureSeq === 0}
      <p>{`Verification failed: ${verification.failureReason ?? 'vault verification failed'}. The vault is now read-only: adding entries, changing rooms or reminders, and export are blocked. Viewing and search still work.`}</p>
    {:else}
      <p>{`Verification failed at entry ${verification.failureSeq}: ${verification.failureReason}. The vault is now read-only: adding entries, changing rooms or reminders, and export are blocked. Viewing and search still work.`}</p>
    {/if}
    <button type="button" class="recheck" onclick={() => onrecheck()}>Re-verify</button>
  </div>
{/if}
