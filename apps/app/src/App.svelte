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
  import {
    dispatchDueReminders,
    loadReminderMarkers,
    NOTIFY_INTERVAL_MS,
    saveReminderMarkers,
    syncScheduledReminders,
  } from './lib/notifications';
  import type { ReminderMarkers } from './lib/reminders';
  import { initialPlatformInfo } from './lib/platform';
  import { localDateString } from './lib/time';
  import type {
    EntryView,
    NewEntryInput,
    PlatformInfo,
    ReminderView,
    VaultSnapshot,
  } from './lib/types';

  type Tab = 'timeline' | 'rooms' | 'search' | 'reminders';

  let snapshot = $state<VaultSnapshot | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let activeTab = $state<Tab>('timeline');
  let selectedEntry = $state<EntryView | null>(null);
  let addingEntry = $state(false);
  let exportDate = $state(localDateString());
  let platform = $state<PlatformInfo>(initialPlatformInfo());
  let markerVaultId = '';
  let reminderMarkers: ReminderMarkers = {};
  let lastScheduledSignature = '';
  let scheduling = false;
  let schedulePending = false;

  function messageOf(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function markersFor(vaultId: string): ReminderMarkers {
    if (markerVaultId !== vaultId) {
      markerVaultId = vaultId;
      reminderMarkers = loadReminderMarkers(vaultId);
    }
    return reminderMarkers;
  }

  function clearReminderMarker(id: string): void {
    const vaultId = snapshot?.info.vaultId;
    if (!vaultId) {
      return;
    }
    const markers = markersFor(vaultId);
    if (markers[id] !== undefined) {
      delete markers[id];
      saveReminderMarkers(vaultId, markers);
    }
  }

  function resetVaultView(): void {
    activeTab = 'timeline';
    selectedEntry = null;
    addingEntry = false;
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

  async function handleMobileOpen(): Promise<void> {
    if (busy) {
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      snapshot = await api.openLiveVault();
      platform = { ...platform, liveVaultExists: true };
      resetVaultView();
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  async function handleMobileCreate(): Promise<void> {
    if (busy) {
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      snapshot = await api.createLiveVault();
      platform = { ...platform, liveVaultExists: true };
      resetVaultView();
    } catch (err) {
      error = messageOf(err);
    } finally {
      busy = false;
    }
  }

  async function refreshAfterFailure(): Promise<void> {
    if (!snapshot) {
      return;
    }
    try {
      snapshot = await api.verifyVault();
      syncSelection();
    } catch (err) {
      if (messageOf(err).includes('no vault is open')) {
        // The backend session is gone (for example after a failed post-import
        // reopen): clear stale data and return to the gate instead of showing
        // entries whose actions would all fail.
        snapshot = null;
        if (platform.mobile) {
          platform = { ...platform, liveVaultExists: true };
        }
        resetVaultView();
      }
      // otherwise keep the previous snapshot; the original error is already shown
    }
  }

  async function handleMobileImport(): Promise<void> {
    if (busy) {
      return;
    }
    const existingLiveVault = snapshot !== null || platform.liveVaultExists;
    if (existingLiveVault) {
      const confirmed = window.confirm(
        'Importing a vault file replaces the current live vault on this device. The current live vault and its entries will be replaced and cannot be recovered. Continue?',
      );
      if (!confirmed) {
        return;
      }
    }
    busy = true;
    error = null;
    notice = null;
    try {
      const imported = await api.importLiveVault();
      if (!imported) {
        return;
      }
      snapshot = imported;
      platform = { ...platform, liveVaultExists: true };
      resetVaultView();
      notice =
        'Imported vault copy into the app-private live vault. Edit it on one device at a time; copies are never merged.';
    } catch (err) {
      error = messageOf(err);
      await refreshAfterFailure();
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
      markerVaultId = '';
      reminderMarkers = {};
      lastScheduledSignature = '';
      if (platform.mobile) {
        platform = { ...platform, liveVaultExists: true };
      } else {
        localStorage.removeItem(LAST_VAULT_KEY);
      }
      resetVaultView();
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
      if (platform.mobile) {
        notice = null;
        const result = await api.exportEvidencePackShare(exportDate);
        await api.shareFile(
          result.archivePath,
          'application/zip',
          result.archiveFilename,
        );
        notice = `Exported evidence pack ZIP ${result.archiveFilename} (${result.entryCount} entries, ${result.mediaCount} media, manifest ${result.manifestSha256}) and opened the share sheet.`;
      } else {
        const parentDir = await dialogs.pickExportDirectory();
        if (!parentDir) {
          return;
        }
        notice = null;
        const result = await api.exportEvidencePack(exportDate, parentDir);
        notice = `Exported evidence pack to ${result.path} (${result.entryCount} entries, ${result.mediaCount} media, manifest ${result.manifestSha256}).`;
      }
    } catch (err) {
      error = messageOf(err);
      await refreshAfterFailure();
    } finally {
      busy = false;
    }
  }

  async function handleExportVaultCopy(): Promise<void> {
    if (busy || !snapshot || snapshot.info.readOnly) {
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      const copy = await api.exportVaultCopy();
      await api.shareFile(copy.path, 'application/octet-stream', copy.filename);
      notice = `Exported vault copy ${copy.filename} (${copy.byteLen} bytes) to the app cache and opened the share sheet. One writer at a time: move the vault with export vault copy then import vault copy; separate copies are never merged.`;
    } catch (err) {
      error = messageOf(err);
      await refreshAfterFailure();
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
    clearReminderMarker(id);
  }

  async function handleCompleteReminder(id: string): Promise<void> {
    const ok = await applyMutation(() => api.completeReminder(id, Date.now()));
    if (!ok) {
      throw new Error(error ?? 'Could not complete reminder');
    }
    clearReminderMarker(id);
  }

  async function handleDeleteReminder(id: string): Promise<void> {
    const ok = await applyMutation(() => api.deleteReminder(id));
    if (!ok) {
      throw new Error(error ?? 'Could not delete reminder');
    }
    clearReminderMarker(id);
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
    const vaultId = current.info.vaultId;
    const markers = markersFor(vaultId);
    try {
      await dispatchDueReminders(current.reminders, Date.now(), markers);
    } catch {
      // notifications are best-effort; the reminder stays pending on failure
    } finally {
      saveReminderMarkers(vaultId, markers);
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

  function reminderScheduleSignature(
    vaultId: string,
    reminders: ReminderView[],
  ): string {
    return `${vaultId}\n${reminders
      .map(
        (reminder) =>
          `${reminder.id}:${reminder.dueAt}:${reminder.completedAt ?? ''}:${reminder.title}`,
      )
      .join('|')}`;
  }

  async function runScheduledSync(): Promise<void> {
    if (scheduling) {
      schedulePending = true;
      return;
    }
    scheduling = true;
    try {
      do {
        schedulePending = false;
        const current = snapshot;
        if (!current || !platform.mobile) {
          lastScheduledSignature = '';
          break;
        }
        const vaultId = current.info.vaultId;
        const signature = reminderScheduleSignature(vaultId, current.reminders);
        if (signature === lastScheduledSignature) {
          break;
        }
        const markers = markersFor(vaultId);
        const scheduled = await syncScheduledReminders(
          current.reminders,
          Date.now(),
          markers,
        );
        for (const id of scheduled) {
          const reminder = current.reminders.find((item) => item.id === id);
          if (reminder) {
            markers[id] = reminder.dueAt;
          }
        }
        saveReminderMarkers(vaultId, markers);
        lastScheduledSignature = signature;
      } while (schedulePending);
    } catch {
      // scheduling is best-effort; reminders stay pending in the vault
    } finally {
      scheduling = false;
    }
  }

  $effect(() => {
    const current = snapshot;
    if (!current || !platform.mobile) {
      lastScheduledSignature = '';
      return;
    }
    const signature = reminderScheduleSignature(
      current.info.vaultId,
      current.reminders,
    );
    if (signature !== lastScheduledSignature || schedulePending) {
      void runScheduledSync();
    }
  });

  onMount(() => {
    let cancelled = false;
    const bootstrap = async () => {
      try {
        const info = await api.platformInfo();
        if (!cancelled) {
          platform = info;
        }
      } catch (err) {
        if (!cancelled) {
          error = messageOf(err);
        }
      }
      if (cancelled || snapshot || busy) {
        return;
      }
      if (platform.mobile) {
        if (platform.liveVaultExists) {
          await handleMobileOpen();
        }
      } else {
        const lastPath = localStorage.getItem(LAST_VAULT_KEY);
        if (lastPath) {
          void openPath(lastPath);
        }
      }
    };
    void bootstrap();
    const timer = window.setInterval(() => {
      void runNotifications();
    }, NOTIFY_INTERVAL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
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
      mobile={platform.mobile}
      liveVaultExists={platform.liveVaultExists}
      onopen={() => (platform.mobile ? handleMobileOpen() : handleOpen())}
      oncreate={() => (platform.mobile ? handleMobileCreate() : handleCreate())}
      onimport={() => handleMobileImport()}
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
          {#if platform.mobile}
            <button
              type="button"
              onclick={() => handleExportVaultCopy()}
              disabled={busy || snapshot.info.readOnly}
            >
              Export vault copy
            </button>
            <button
              type="button"
              onclick={() => handleMobileImport()}
              disabled={busy}
            >
              Import vault copy
            </button>
          {/if}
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
        {#if platform.mobile}
          <p class="one-writer-hint">
            One writer at a time: edit the vault on one device at a time; moving it uses
            export vault copy then import vault copy; separate copies are never merged.
          </p>
          <p class="export-hint">
            Writes evidence-pack-YYYY-MM-DD.zip in the app cache and opens the Android share
            sheet (evidence-pack.pdf, manifest.json and original media). Original photo files
            are copied unchanged and may contain embedded EXIF/GPS metadata.
          </p>
        {:else}
          <p class="export-hint">
            Writes evidence-pack-YYYY-MM-DD/ (evidence-pack.pdf, manifest.json and original
            media) into a folder you choose. Original photo files are copied unchanged and
            may contain embedded EXIF/GPS metadata.
          </p>
        {/if}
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
            mobile={platform.mobile}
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
