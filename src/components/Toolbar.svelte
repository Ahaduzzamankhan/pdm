<script lang="ts">
  import {
    Plus,
    Play,
    Pause,
    X,
    Trash2,
    FolderOpen,
    Settings,
    Search,
    PanelRight,
  } from "lucide-svelte";
  import { downloads } from "../stores/downloads.svelte";
  import { ui } from "../stores/ui.svelte";
  import { api } from "../services/api";
  import { canResume, isActive } from "../services/format";

  const hasSelection = $derived(downloads.selection.length > 0);
  const canPause = $derived(
    downloads.selectedItems.some((item) => isActive(item.status) || item.status === "queued"),
  );
  const canStart = $derived(downloads.selectedItems.some((item) => canResume(item.status)));
  const canCancel = $derived(
    downloads.selectedItems.some((item) => isActive(item.status) || item.status === "queued"),
  );
  const canOpenFolder = $derived(downloads.selection.length === 1);

  async function openFolder() {
    const id = downloads.selection[0];
    if (!id) return;
    try {
      await api.openDownloadFolder(id);
    } catch (error) {
      ui.notify(String(error), "error");
    }
  }

  async function retrySelected() {
    try {
      await downloads.resumeSelected();
    } catch (error) {
      ui.notify(String(error), "error");
    }
  }
</script>

<div class="toolbar">
  <div class="group">
    <button class="btn primary" type="button" onclick={() => ui.openNewDownload()} title="New download (Ctrl+N)">
      <Plus size={14} strokeWidth={2.2} />
      New Download
    </button>
  </div>

  <div class="separator"></div>

  <div class="group">
    <button
      class="btn"
      type="button"
      disabled={!canStart}
      onclick={retrySelected}
      title="Resume or retry the selected downloads"
    >
      <Play size={13} strokeWidth={2} />
      Resume
    </button>
    <button
      class="btn"
      type="button"
      disabled={!canPause}
      onclick={() => downloads.pauseSelected()}
      title="Pause the selected downloads"
    >
      <Pause size={13} strokeWidth={2} />
      Pause
    </button>
    <button
      class="btn"
      type="button"
      disabled={!canCancel}
      onclick={() => downloads.cancelSelected()}
      title="Stop the selected downloads"
    >
      <X size={13} strokeWidth={2} />
      Cancel
    </button>
    <button
      class="btn"
      type="button"
      disabled={!hasSelection}
      onclick={() => downloads.removeSelected(false)}
      title="Remove from the list (keeps the file)"
    >
      <Trash2 size={13} strokeWidth={2} />
      Remove
    </button>
    <button
      class="btn"
      type="button"
      disabled={!canOpenFolder}
      onclick={openFolder}
      title="Show in Explorer"
    >
      <FolderOpen size={13} strokeWidth={2} />
      Open Folder
    </button>
  </div>

  <div class="spacer"></div>

  <label class="search" aria-label="Search downloads">
    <Search size={13} strokeWidth={2} class="search-icon" />
    <input
      id="global-search"
      class="search-input"
      type="search"
      placeholder="Search downloads"
      bind:value={downloads.search}
      autocomplete="off"
      spellcheck="false"
    />
    {#if downloads.search}
      <button class="search-clear" type="button" aria-label="Clear search" onclick={() => (downloads.search = "")}>
        <X size={12} strokeWidth={2} />
      </button>
    {/if}
  </label>

  <div class="separator"></div>

  <div class="group">
    <button
      class="btn icon-only"
      type="button"
      title={ui.detailsVisible ? "Hide details panel" : "Show details panel"}
      aria-pressed={ui.detailsVisible}
      onclick={() => (ui.detailsVisible = !ui.detailsVisible)}
    >
      <PanelRight size={14} strokeWidth={2} />
    </button>
    <button
      class="btn icon-only"
      type="button"
      title="Settings (Ctrl+,)"
      onclick={() => ui.openSettings()}
    >
      <Settings size={14} strokeWidth={2} />
    </button>
  </div>
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--toolbar-h);
    padding: 0 var(--space-4);
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .group {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .separator {
    width: 1px;
    height: 20px;
    margin: 0 var(--space-2);
    background: var(--border);
  }

  .spacer {
    flex: 1;
  }

  .search {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 224px;
    height: 26px;
    padding: 0 var(--space-3);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    transition: border-color var(--fast) var(--ease), box-shadow var(--fast) var(--ease);
  }

  .search:focus-within {
    background: var(--bg);
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  :global(.search-icon) {
    color: var(--text-tertiary);
    flex: none;
  }

  .search-input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    font-size: var(--fs-12);
    color: var(--text);
    background: transparent;
    border: 0;
  }

  .search-input::-webkit-search-cancel-button {
    display: none;
  }

  .search-clear {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    color: var(--text-tertiary);
    background: transparent;
    border: 0;
    border-radius: 2px;
    cursor: default;
  }

  .search-clear:hover {
    color: var(--text);
    background: var(--hover);
  }
</style>
