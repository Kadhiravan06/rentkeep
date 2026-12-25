<script lang="ts">
  import { onMount } from 'svelte';
  import { LAST_VAULT_KEY } from './lib/api';
  import * as api from './lib/api';
  import * as dialogs from './lib/dialogs';
  import VaultGate from './components/VaultGate.svelte';
  import VerificationBanner from './components/VerificationBanner.svelte';
  import Timeline from './components/Timeline.svelte';
  import EntryDetail from './components/EntryDetail.svelte';
  import AddEntryForm from './components/AddEntryForm.svelte';
  import RoomsPanel from './components/RoomsPanel.svelte';
  import SearchPanel from './components/SearchPanel.svelte';
  import RemindersPanel from './components/RemindersPanel.svelte';
  import { dispatchDueReminders, NOTIFY_INTERVAL_MS } from './lib/notifications';
  import { localDateString } from './lib/time';
  import type { EntryView, NewEntryInput, VaultSnapshot } from './lib/types';

  type Tab = 'timeline' | 'rooms' | 'search' | 'reminders';

  let snapshot = $state<VaultSnapshot | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let activeTab = $state<Tab>('timeline');
  let selectedEntry = $state<EntryView | null>(null);
  let addingEntry = $state(false);
  let exportDate = $state(localDateString());
  const notifiedIds = new Set<string>();

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function syncSelection(): void {
    if (!selectedEntry || !snapshot) {
      return;
    }
    const updated = snapshot.entries.find((entry) => entry.id === selectedEntry?.id);
    selectedEntry = updated ?? null;
  }

  async function openPath(path: string): Promise<void> {
    busy = true;
    error = null;
    notice = null;
    try {
      snapshot = await api.openVault(path);
      localStorage.setItem(LAST_VAULT_KEY, path);
      activeTab = 'timeline';
      selectedEntry = null;
      addingEntry = false;
    } catch (err) {
      error = messageOf(err);
      localStorage.removeItem(LAST_VAULT_KEY);
    } finally {
      busy = false;
    }
  }

  async function handleOpen(): Promise<void> {
    if (busy) {
      return;
    }
    busy = true;
    error = null;
    try {
      const path = await dialogs.pickVaultToOpen();
      if (path) {
        await openPath(path);
      }
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  async function handleCreate(): Promise<void> {
    if (busy) {
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      const path = await dialogs.pickVaultToCreate();
      if (!path) {
        return;
      }
      snapshot = await api.createVault(path);
      localStorage.setItem(LAST_VAULT_KEY, path);
      activeTab = 'timeline';
      selectedEntry = null;
      addingEntry = false;
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  async function applyMutation(
    action: () => Promise<VaultSnapshot>,
  ): Promise<boolean> {
    busy = true;
    error = null;
    notice = null;
    try {
      snapshot = await action();
      syncSelection();
      return true;
    } catch (err) {
      error = messageOf(err);
      if (snapshot) {
        try {
          snapshot = await api.verifyVault();
          syncSelection();
        } catch {
          // keep the previous snapshot; the error above is already shown
        }
      }
      return false;
    } finally {
      busy = false;
    }
  }

  async function handleRecheck(): Promise<void> {
    await applyMutation(() => api.verifyVault());
  }

  function selectTab(tab: Tab): void {
    activeTab = tab;
    notice = null;
  }

  async function handleClose(): Promise<void> {
    busy = true;
    error = null;
    notice = null;
    try {
      await api.closeVault();
      snapshot = null;
      localStorage.removeItem(LAST_VAULT_KEY);
      activeTab = 'timeline';
      selectedEntry = null;
      addingEntry = false;
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  async function handleExport(): Promise<void> {
    if (busy || !snapshot || snapshot.info.readOnly || exportDate.trim() === '') {
      return;
    }
    busy = true;
    error = null;
    try {
      const parentDir = await dialogs.pickExportDirectory();
      if (!parentDir) {
        return;
      }
      notice = null;
      const result = await api.exportEvidencePack(exportDate, parentDir);
      notice = `Exported evidence pack to ${result.path} (${result.entryCount} entries, ${result.mediaCount} media, manifest ${result.manifestSha256}).`;
    } catch (err) {
      error = messageOf(err);
      if (snapshot) {
        try {
          snapshot = await api.verifyVault();
          syncSelection();
        } catch {
          // keep the previous snapshot; the error above is already shown
        }
      }
    } finally {
      busy = false;
    }
  }

  async function handleAddEntry(input: NewEntryInput): Promise<void> {
    const ok = await applyMutation(() => api.appendEntry(input));
    if (!ok) {
      throw new Error(error ?? 'Could not save entry');
    }
    addingEntry = false;
  }

  async function handleAddRoom(name: string): Promise<void> {
    const ok = await applyMutation(() => api.addRoom(name));
    if (!ok) {
      throw new Error(error ?? 'Could not add room');
    }
  }

  async function handleRenameRoom(id: string, name: string): Promise<void> {
    const ok = await applyMutation(() => api.renameRoom(id, name));
    if (!ok) {
      throw new Error(error ?? 'Could not rename room');
    }
  }

  async function handleDeleteRoom(id: string): Promise<void> {
    const ok = await applyMutation(() => api.deleteRoom(id));
    if (!ok) {
      throw new Error(error ?? 'Could not delete room');
    }
  }

  async function handleCreateReminder(
    title: string,
    dueAt: number,
    entryId: string | null,
  ): Promise<void> {
    const ok = await applyMutation(() => api.createReminder(title, dueAt, entryId));
    if (!ok) {
      throw new Error(error ?? 'Could not add reminder');
    }
  }

  async function handleUpdateReminder(
    id: string,
    title: string,
    dueAt: number,
    entryId: string | null,
  ): Promise<void> {
    const ok = await applyMutation(() => api.updateReminder(id, title, dueAt, entryId));
    if (!ok) {
      throw new Error(error ?? 'Could not update reminder');
    }
    notifiedIds.delete(id);
  }

  async function handleCompleteReminder(id: string): Promise<void> {
    const ok = await applyMutation(() => api.completeReminder(id, Date.now()));
    if (!ok) {
      throw new Error(error ?? 'Could not complete reminder');
    }
  }

  async function handleDeleteReminder(id: string): Promise<void> {
    const ok = await applyMutation(() => api.deleteReminder(id));
    if (!ok) {
      throw new Error(error ?? 'Could not delete reminder');
    }
    notifiedIds.delete(id);
  }

  async function handleFocus(): Promise<void> {
    if (!snapshot || busy) {
      return;
    }
    await applyMutation(() => api.verifyVault());
  }

  async function runNotifications(): Promise<void> {
    const current = snapshot;
    if (!current) {
      return;
    }
    try {
      await dispatchDueReminders(current.reminders, Date.now(), notifiedIds);
    } catch {
      // notifications are best-effort; the reminder stays pending on failure
    }
  }

  $effect(() => {
    const current = snapshot;
    if (!current) {
      return;
    }
    void current.reminders;
    void runNotifications();
  });

  onMount(() => {
    const lastPath = localStorage.getItem(LAST_VAULT_KEY);
    if (lastPath) {
      void openPath(lastPath);
    }
    const timer = window.setInterval(() => {
      void runNotifications();
    }, NOTIFY_INTERVAL_MS);
    return () => window.clearInterval(timer);
  });

  const tabs: { id: Tab; label: string }[] = [
    { id: 'timeline', label: 'Timeline' },
    { id: 'rooms', label: 'Rooms' },
    { id: 'search', label: 'Search' },
    { id: 'reminders', label: 'Reminders' },
  ];
</script>

<svelte:window onfocus={() => handleFocus()} />

<main>
  {#if !snapshot}
    <VaultGate
      {busy}
      {error}
      onopen={() => handleOpen()}
      oncreate={() => handleCreate()}
    />
  {:else}
    <header class="vault-header">
      <div>
        <h1>tenant-evidence</h1>
        <p class="tagline">Local tamper-evident evidence record — not legal advice.</p>
      </div>
      <div class="vault-meta">
        <dl>
          <div>
            <dt>Vault file</dt>
            <dd><span class="path">{snapshot.info.path}</span></dd>
          </div>
          <div>
            <dt>Vault id</dt>
            <dd>{snapshot.info.vaultId}</dd>
          </div>
          <div>
            <dt>Entries</dt>
            <dd>{snapshot.info.entryCount}</dd>
          </div>
          <div>
            <dt>Chain head</dt>
            <dd><code class="hash">{snapshot.info.chainHead}</code></dd>
          </div>
        </dl>
        <div class="vault-actions">
          <label class="export-date">
            Export date
            <input
              type="date"
              aria-label="Export date"
              bind:value={exportDate}
              disabled={busy || snapshot.info.readOnly}
            />
          </label>
          <button type="button" onclick={() => handleRecheck()} disabled={busy}>
            Re-verify
          </button>
          <button
            type="button"
            onclick={() => handleExport()}
            disabled={busy || snapshot.info.readOnly}
          >
            Export full evidence pack
          </button>
          <button type="button" onclick={() => handleClose()} disabled={busy}>
            Close vault
          </button>
        </div>
        <p class="export-hint">
          Writes evidence-pack-YYYY-MM-DD/ (evidence-pack.pdf, manifest.json and original
          media) into a folder you choose. Original photo files are copied unchanged and
          may contain embedded EXIF/GPS metadata.
        </p>
      </div>
    </header>

    <VerificationBanner
      verification={snapshot.info.verification}
      onrecheck={() => handleRecheck()}
    />

    {#if notice}
      <p class="notice" role="status">{notice}</p>
    {/if}
    {#if error}
      <div class="error" role="alert">{error}</div>
    {/if}

    <nav class="tabs" aria-label="Vault sections">
      {#each tabs as tab}
        <button
          type="button"
          class={activeTab === tab.id ? 'active' : ''}
          aria-pressed={activeTab === tab.id}
          onclick={() => selectTab(tab.id)}
        >
          {tab.label}
        </button>
      {/each}
    </nav>

    <section class="tab-panel">
      {#if selectedEntry}
        <EntryDetail entry={selectedEntry} onclose={() => (selectedEntry = null)} />
      {/if}
      {#if activeTab === 'timeline'}
        {#if addingEntry}
          <AddEntryForm
            rooms={snapshot.rooms}
            entries={snapshot.entries}
            readOnly={snapshot.info.readOnly}
            onsubmit={handleAddEntry}
            oncancel={() => (addingEntry = false)}
          />
        {/if}
        {#if snapshot.entriesError}
          <p class="error" role="alert">{snapshot.entriesError}</p>
        {/if}
        <Timeline
          entries={snapshot.entries}
          rooms={snapshot.rooms}
          readOnly={snapshot.info.readOnly}
          onselect={(entry) => (selectedEntry = entry)}
          onadd={() => (addingEntry = true)}
        />
      {:else if activeTab === 'rooms'}
        <RoomsPanel
          rooms={snapshot.rooms}
          readOnly={snapshot.info.readOnly}
          onadd={handleAddRoom}
          onrename={handleRenameRoom}
          ondelete={handleDeleteRoom}
        />
      {:else if activeTab === 'search'}
        <SearchPanel
          onsearch={(query) => api.searchEntries(query)}
          onselect={(entry) => (selectedEntry = entry)}
        />
      {:else}
        <RemindersPanel
          reminders={snapshot.reminders}
          entries={snapshot.entries}
          readOnly={snapshot.info.readOnly}
          oncreate={handleCreateReminder}
          onupdate={handleUpdateReminder}
          oncomplete={handleCompleteReminder}
          ondelete={handleDeleteReminder}
        />
      {/if}
    </section>
  {/if}
</main>
