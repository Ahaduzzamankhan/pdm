<script lang="ts">
  import { onMount } from "svelte";
  import {
    ArrowDown,
    ArrowUp,
    Columns3,
    Copy,
    Download as DownloadIcon,
    ExternalLink,
    FolderOpen,
    Pause,
    Play,
    Plus,
    RotateCcw,
    Trash2,
    X,
  } from "lucide-svelte";
  import {
    COLUMNS,
    DEFAULT_HIDDEN,
    DEFAULT_WIDTHS,
    loadLayout,
    saveLayout,
    type ColumnDef,
    type ColumnId,
  } from "./columns";
  import { downloads } from "../../stores/downloads.svelte";
  import { settings } from "../../stores/settings.svelte";
  import { ui } from "../../stores/ui.svelte";
  import { api } from "../../services/api";
  import {
    canResume,
    formatBytes,
    formatDate,
    formatEta,
    formatSpeed,
    isActive,
    progressLabel,
    progressOf,
    statusLabel,
  } from "../../services/format";
  import type { Download } from "../../services/types";

  let widths = $state<Record<string, number>>({ ...DEFAULT_WIDTHS });
  let hidden = $state<ColumnId[]>([...DEFAULT_HIDDEN]);
  let columnsOpen = $state(false);
  let anchor = $state<string | null>(null);
  let menu = $state<{ x: number; y: number } | null>(null);
  let resizing = $state<ColumnId | null>(null);
  let picker: HTMLDivElement | undefined = $state();

  onMount(() => {
    const layout = loadLayout();
    widths = layout.widths as Record<string, number>;
    hidden = layout.hidden;
  });

  const visibleColumns = $derived(COLUMNS.filter((column) => !hidden.includes(column.id)));

  const template = $derived(
    `${visibleColumns.map((column) => `${widths[column.id] ?? column.width}px`).join(" ")} minmax(0, 1fr)`,
  );

  const viewTitle = $derived.by(() => {
    if (downloads.categoryFilter !== null) {
      return settings.categories.find((category) => category.id === downloads.categoryFilter)?.name ?? "Category";
    }
    switch (downloads.filter) {
      case "downloading":
        return "Downloading";
      case "queued":
        return "Queue";
      case "paused":
        return "Paused";
      case "completed":
        return "Completed";
      case "failed":
        return "Failed";
      default:
        return "All Downloads";
    }
  });

  const contextItem = $derived.by(() => {
    if (menu === null) return null;
    const ids = new Set(downloads.selection);
    const selected = downloads.items.filter((item) => ids.has(item.id));
    return { items: selected, single: selected.length === 1 ? selected[0] : null };
  });

  const contextCanResume = $derived(contextItem?.items.some((item) => canResume(item.status) || item.status === "queued") ?? false);
  const contextCanPause = $derived(contextItem?.items.some((item) => isActive(item.status) || item.status === "queued") ?? false);
  const contextCanCancel = $derived(contextItem?.items.some((item) => isActive(item.status) || item.status === "queued") ?? false);

  function persist() {
    saveLayout({ widths, hidden });
  }

  function toggleColumn(id: ColumnId) {
    if (hidden.includes(id)) {
      hidden = hidden.filter((value) => value !== id);
    } else {
      if (visibleColumns.length === 1) return;
      hidden = [...hidden, id];
    }
    persist();
  }

  function resetColumns() {
    widths = { ...DEFAULT_WIDTHS };
    hidden = [...DEFAULT_HIDDEN];
    persist();
  }

  function startResize(event: PointerEvent, column: ColumnDef) {
    event.preventDefault();
    event.stopPropagation();
    const startX = event.clientX;
    const startWidth = widths[column.id] ?? column.width;
    resizing = column.id;

    const move = (moveEvent: PointerEvent) => {
      const next = Math.max(column.min, Math.round(startWidth + moveEvent.clientX - startX));
      widths = { ...widths, [column.id]: next };
    };
    const up = () => {
      resizing = null;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      persist();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  function onRowClick(event: MouseEvent, item: Download) {
    if (event.shiftKey && anchor) {
      downloads.selectRange(anchor, item.id);
    } else if (event.ctrlKey || event.metaKey) {
      downloads.toggle(item.id);
      anchor = item.id;
    } else {
      downloads.selectOnly(item.id);
      anchor = item.id;
    }
    if (!ui.detailsVisible) ui.detailsVisible = true;
  }

  function onRowContext(event: MouseEvent, item: Download) {
    event.preventDefault();
    if (!downloads.isSelected(item.id)) downloads.selectOnly(item.id);
    anchor = item.id;
    menu = { x: event.clientX, y: event.clientY };
  }

  async function run(action: () => Promise<unknown>) {
    menu = null;
    try {
      await action();
    } catch (error) {
      ui.notify(error instanceof Error ? error.message : String(error), "error");
    }
  }

  function openFile(id: string) {
    return run(() => api.openDownloadFile(id));
  }

  function openFolder(id: string) {
    return run(() => api.openDownloadFolder(id));
  }

  function copyUrl(url: string) {
    menu = null;
    void navigator.clipboard
      .writeText(url)
      .then(() => ui.notify("URL copied", "success"))
      .catch(() => ui.notify("Could not copy the URL", "error"));
  }

  function removeOne(id: string, deleteFile: boolean) {
    if (deleteFile && !window.confirm("Delete this download and its file from disk?")) return;
    return run(() => downloads.removeOne(id, deleteFile));
  }

  function removeMany(deleteFile: boolean) {
    const count = downloads.selection.length;
    if (deleteFile && !window.confirm(`Delete ${count} downloads and their files from disk?`)) return;
    return run(() => downloads.removeSelected(deleteFile));
  }

  function clearFilters() {
    downloads.search = "";
    downloads.setFilter("all");
  }

  function cellClass(column: ColumnDef) {
    return column.align === "right" ? "cell right" : "cell";
  }
</script>

<div class="table-view">
  <div class="table-bar">
    <div class="view-title">
      <span>{viewTitle}</span>
      <span class="count numeric">{downloads.visible.length}</span>
    </div>

    <div class="bar-actions">
      <div class="columns-picker" bind:this={picker}>
        <button
          class="btn small"
          type="button"
          aria-haspopup="menu"
          aria-expanded={columnsOpen}
          onclick={() => (columnsOpen = !columnsOpen)}
        >
          <Columns3 size={13} strokeWidth={2} />
          Columns
        </button>
        {#if columnsOpen}
          <div class="menu columns-menu" role="menu">
            <div class="menu-label">Visible columns</div>
            {#each COLUMNS as column (column.id)}
              <label class="column-option">
                <input
                  type="checkbox"
                  checked={!hidden.includes(column.id)}
                  onchange={() => toggleColumn(column.id)}
                />
                <span>{column.label}</span>
              </label>
            {/each}
            <div class="menu-separator"></div>
            <button class="menu-item" type="button" onclick={resetColumns}>Reset to defaults</button>
          </div>
        {/if}
      </div>
    </div>
  </div>

  <div class="grid-scroll" role="grid" aria-label="Downloads">
    <div class="header-row" role="row" style="grid-template-columns: {template}">
      {#each visibleColumns as column (column.id)}
        <div class="header-cell" class:right={column.align === "right"} role="columnheader">
          {#if column.sortKey}
            <button
              type="button"
              class="sort-button"
              class:active={downloads.sortKey === column.sortKey}
              onclick={() => column.sortKey && downloads.setSort(column.sortKey)}
            >
              <span>{column.label}</span>
              {#if downloads.sortKey === column.sortKey}
                {#if downloads.sortDir === "asc"}
                  <ArrowUp size={11} strokeWidth={2.2} />
                {:else}
                  <ArrowDown size={11} strokeWidth={2.2} />
                {/if}
              {/if}
            </button>
          {:else}
            <span class="label">{column.label}</span>
          {/if}
          <div
            class="resize"
            class:busy={resizing === column.id}
            role="separator"
            aria-orientation="vertical"
            onpointerdown={(event) => startResize(event, column)}
          ></div>
        </div>
      {/each}
      <div class="header-filler"></div>
    </div>

    {#if downloads.loading}
      <div class="state">Loading downloads…</div>
    {:else if downloads.items.length === 0}
      <div class="state empty">
        <DownloadIcon size={22} strokeWidth={1.6} />
        <p class="state-title">No downloads yet</p>
        <p class="state-text">Paste a link and PDM will split it across several connections.</p>
        <button class="btn primary" type="button" onclick={() => ui.openNewDownload()}>
          <Plus size={14} strokeWidth={2.2} />
          New Download
        </button>
        <p class="hint">or press <kbd>Ctrl</kbd> <kbd>N</kbd></p>
      </div>
    {:else if downloads.visible.length === 0}
      <div class="state empty">
        <p class="state-title">No downloads match this view</p>
        <p class="state-text">Try another filter, or clear the search.</p>
        <button class="btn outline" type="button" onclick={clearFilters}>Clear filters</button>
      </div>
    {:else}
      <div class="rows">
        {#each downloads.visible as item (item.id)}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            class="row"
            class:selected={downloads.isSelected(item.id)}
            class:anchor={anchor === item.id && downloads.isSelected(item.id)}
            role="row"
            data-download-id={item.id}
            tabindex="-1"
            style="grid-template-columns: {template}"
            onclick={(event) => onRowClick(event, item)}
            oncontextmenu={(event) => onRowContext(event, item)}
            ondblclick={() => (item.status === "completed" ? openFile(item.id) : null)}
          >
            {#each visibleColumns as column (column.id)}
              <div class={cellClass(column)} role="gridcell" title={column.id === "fileName" ? item.destination : undefined}>
                {#if column.id === "fileName"}
                  <span class="status-dot" data-status={item.status}></span>
                  <span class="name truncate">{item.fileName}</span>
                {:else if column.id === "size"}
                  <span class="numeric">{formatBytes(item.totalBytes)}</span>
                {:else if column.id === "progress"}
                  <div class="progress-cell">
                    <div
                      class="progress"
                      class:paused={item.status === "paused" || item.status === "canceled"}
                      class:completed={item.status === "completed"}
                      class:failed={item.status === "failed"}
                      class:indeterminate={isActive(item.status) && !item.totalBytes}
                    >
                      <div class="bar" style="width: {Math.round(progressOf(item) * 100)}%"></div>
                    </div>
                    <span class="pct numeric">{progressLabel(item)}</span>
                  </div>
                {:else if column.id === "status"}
                  <span class="status-text" data-status={item.status}>{statusLabel(item.status)}</span>
                {:else if column.id === "speed"}
                  <span class="numeric" class:muted={!isActive(item.status)}>
                    {isActive(item.status) ? formatSpeed(item.speed) : "—"}
                  </span>
                {:else if column.id === "eta"}
                  <span class="numeric" class:muted={!isActive(item.status)}>
                    {isActive(item.status) ? formatEta(item.etaSecs) : "—"}
                  </span>
                {:else if column.id === "dateAdded"}
                  <span class="muted numeric">{formatDate(item.createdAt)}</span>
                {:else if column.id === "connections"}
                  <span class="numeric muted">
                    {item.activeConnections}/{item.connections}
                  </span>
                {/if}
              </div>
            {/each}
            <div class="filler"></div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>

<svelte:window
  onmousedown={(event) => {
    if (columnsOpen && picker && !picker.contains(event.target as Node)) columnsOpen = false;
  }}
/>

{#if menu && contextItem}
  {@const single = contextItem.single}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="menu context-menu"
    role="menu"
    tabindex="-1"
    style="left: {menu.x}px; top: {menu.y}px"
    onclick={(event) => event.stopPropagation()}
  >
    {#if contextItem.items.length > 1}
      <div class="menu-label">{contextItem.items.length} downloads selected</div>
    {/if}
    <button
      class="menu-item"
      type="button"
      disabled={!contextCanResume}
      onclick={() => run(() => downloads.resumeSelected())}
    >
      <RotateCcw size={13} strokeWidth={2} />
      {downloads.selectedItems.every((item) => item.status === "paused") ? "Resume" : "Retry / Resume"}
    </button>
    <button
      class="menu-item"
      type="button"
      disabled={!contextCanPause}
      onclick={() => run(() => downloads.pauseSelected())}
    >
      <Pause size={13} strokeWidth={2} />
      Pause
    </button>
    <button
      class="menu-item"
      type="button"
      disabled={!contextCanCancel}
      onclick={() => run(() => downloads.cancelSelected())}
    >
      <X size={13} strokeWidth={2} />
      Cancel
    </button>

    {#if single}
      <div class="menu-separator"></div>
      <button
        class="menu-item"
        type="button"
        disabled={single.status !== "completed"}
        onclick={() => openFile(single.id)}
      >
        <ExternalLink size={13} strokeWidth={2} />
        Open file
      </button>
      <button class="menu-item" type="button" onclick={() => openFolder(single.id)}>
        <FolderOpen size={13} strokeWidth={2} />
        Open folder
      </button>
      <button class="menu-item" type="button" onclick={() => copyUrl(single.url)}>
        <Copy size={13} strokeWidth={2} />
        Copy URL
      </button>
    {/if}

    <div class="menu-separator"></div>
    {#if single}
      <button class="menu-item danger" type="button" onclick={() => removeOne(single.id, false)}>
        <Trash2 size={13} strokeWidth={2} />
        Remove from list
      </button>
      <button class="menu-item danger" type="button" onclick={() => removeOne(single.id, true)}>
        <Trash2 size={13} strokeWidth={2} />
        Remove and delete file
      </button>
    {:else}
      <button class="menu-item danger" type="button" onclick={() => removeMany(false)}>
        <Trash2 size={13} strokeWidth={2} />
        Remove {contextItem.items.length} from list
      </button>
      <button class="menu-item danger" type="button" onclick={() => removeMany(true)}>
        <Trash2 size={13} strokeWidth={2} />
        Remove and delete files
      </button>
    {/if}
    <div class="menu-separator"></div>
    <button class="menu-item" type="button" onclick={() => (menu = null)}>
      <Play size={13} strokeWidth={2} class="invisible" />
      Dismiss
    </button>
  </div>
  <!-- Click anywhere else closes the menu. -->
  <div
    class="menu-catcher"
    role="presentation"
    onclick={() => (menu = null)}
    oncontextmenu={(event) => {
      event.preventDefault();
      menu = null;
    }}
  ></div>
{/if}

<style>
  .table-view {
    display: grid;
    grid-template-rows: 34px minmax(0, 1fr);
    height: 100%;
    min-height: 0;
    background: var(--bg);
  }

  .table-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 0 var(--space-4) 0 var(--space-5);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .view-title {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    font-size: var(--fs-12);
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .count {
    font-size: var(--fs-11);
    font-weight: 400;
    color: var(--text-tertiary);
  }

  .bar-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .columns-picker {
    position: relative;
  }

  .columns-menu {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 30;
    min-width: 188px;
  }

  .column-option {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: 25px;
    padding: 0 var(--space-4);
    font-size: var(--fs-12);
    border-radius: var(--radius-sm);
    cursor: default;
  }

  .column-option:hover {
    background: var(--hover);
  }

  .column-option input {
    width: 13px;
    height: 13px;
    margin: 0;
    accent-color: var(--accent);
  }

  .grid-scroll {
    position: relative;
    min-height: 0;
    overflow: auto;
  }

  .header-row {
    position: sticky;
    top: 0;
    z-index: 3;
    display: grid;
    height: var(--header-h);
    background: var(--bg-sunken);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .header-cell {
    position: relative;
    display: flex;
    align-items: center;
    padding: 0 var(--space-4) 0 var(--space-5);
    font-size: var(--fs-11);
    font-weight: 600;
    color: var(--text-secondary);
    border-right: 1px solid var(--border);
    overflow: hidden;
  }

  .header-cell.right {
    justify-content: flex-end;
  }

  .header-cell .label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sort-button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 0;
    font-size: var(--fs-11);
    font-weight: 600;
    color: inherit;
    background: transparent;
    border: 0;
    cursor: default;
  }

  .sort-button:hover {
    color: var(--text);
  }

  .sort-button.active {
    color: var(--text);
  }

  .sort-button span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .header-filler {
    border-bottom: 0;
  }

  .resize {
    position: absolute;
    top: 0;
    right: -3px;
    width: 7px;
    height: 100%;
    cursor: col-resize;
    z-index: 2;
  }

  .resize:hover,
  .resize.busy {
    background: var(--accent-soft-strong);
    box-shadow: inset -1px 0 0 var(--accent);
  }

  .rows {
    display: flex;
    flex-direction: column;
  }

  .row {
    display: grid;
    align-items: center;
    height: var(--row-h);
    border-bottom: 1px solid color-mix(in srgb, var(--border) 55%, transparent);
    cursor: default;
    user-select: none;
  }

  .row:hover {
    background: var(--hover);
  }

  .row.selected {
    background: var(--accent-soft);
  }

  .row.selected:hover {
    background: var(--accent-soft-strong);
  }

  .row.anchor {
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .cell {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    height: 100%;
    padding: 0 var(--space-4) 0 var(--space-5);
    font-size: var(--fs-12);
    overflow: hidden;
  }

  .cell.right {
    justify-content: flex-end;
    text-align: right;
  }

  .filler {
    min-width: 0;
  }

  .name {
    min-width: 0;
    color: var(--text);
  }

  .progress-cell {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    width: 100%;
    min-width: 0;
  }

  .progress-cell .progress {
    flex: 1;
    min-width: 32px;
  }

  .pct {
    flex: none;
    width: 38px;
    font-size: var(--fs-11);
    color: var(--text-secondary);
    text-align: right;
  }

  .status-text {
    font-size: var(--fs-11);
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .status-text[data-status="downloading"],
  .status-text[data-status="connecting"] {
    color: var(--status-active);
  }

  .status-text[data-status="completed"] {
    color: var(--status-completed);
  }

  .status-text[data-status="failed"] {
    color: var(--status-failed);
  }

  .status-text[data-status="paused"] {
    color: var(--status-paused);
  }

  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    height: 100%;
    padding: var(--space-7);
    font-size: var(--fs-12);
    color: var(--text-secondary);
    text-align: center;
  }

  .state.empty {
    color: var(--text-secondary);
  }

  .state.empty :global(svg) {
    color: var(--text-tertiary);
  }

  .state-title {
    font-size: var(--fs-13);
    font-weight: 600;
    color: var(--text);
  }

  .state-text {
    max-width: 340px;
    line-height: 1.45;
  }

  .hint {
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .context-menu {
    position: fixed;
    z-index: 45;
    min-width: 204px;
  }

  .menu-catcher {
    position: fixed;
    inset: 0;
    z-index: 44;
  }

  .invisible {
    opacity: 0;
  }
</style>
