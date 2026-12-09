<script lang="ts">
  import {
    Copy,
    ExternalLink,
    FolderOpen,
    Pause,
    Play,
    RotateCcw,
    Trash2,
    X,
  } from "lucide-svelte";
  import { downloads } from "../../stores/downloads.svelte";
  import { ui } from "../../stores/ui.svelte";
  import { api } from "../../services/api";
  import {
    canResume,
    formatBytes,
    formatClock,
    formatEta,
    formatSpeed,
    isActive,
    progressLabel,
    progressOf,
    statusLabel,
  } from "../../services/format";
  import type { Segment } from "../../services/types";

  const item = $derived(downloads.focused);
  const pct = $derived(item ? Math.round(progressOf(item) * 100) : 0);
  const active = $derived(item ? isActive(item.status) || item.status === "queued" : false);

  async function run(action: () => Promise<unknown>) {
    try {
      await action();
    } catch (error) {
      ui.notify(error instanceof Error ? error.message : String(error), "error");
    }
  }

  function copyUrl(url: string) {
    void navigator.clipboard
      .writeText(url)
      .then(() => ui.notify("URL copied", "success"))
      .catch(() => ui.notify("Could not copy the URL", "error"));
  }

  function segmentPercent(segment: Segment): number {
    const length = segment.end - segment.start + 1;
    if (length <= 0) return 0;
    return Math.min(100, Math.round((segment.downloaded / length) * 100));
  }

  function removeItem(id: string) {
    if (!window.confirm("Remove this download from the list? The file stays on disk.")) return;
    void run(() => downloads.removeOne(id, false));
  }
</script>

<aside class="details">
  <header class="details-header">
    <span class="title">Details</span>
    <button
      class="btn icon-only small"
      type="button"
      aria-label="Hide details"
      onclick={() => (ui.detailsVisible = false)}
    >
      <X size={13} strokeWidth={2} />
    </button>
  </header>

  {#if !item}
    <div class="details-empty">Select a download to see its details.</div>
  {:else}
    <div class="details-body">
      <div class="file-head">
        <span class="file-name">{item.fileName}</span>
        <div class="file-meta">
          <span class="status-pill" data-status={item.status}>
            <span class="status-dot" data-status={item.status}></span>
            {statusLabel(item.status)}
          </span>
          {#if item.category}<span class="muted">· {item.category}</span>{/if}
        </div>
      </div>

      <div class="progress-block">
        <div
          class="progress big"
          class:paused={item.status === "paused" || item.status === "canceled"}
          class:completed={item.status === "completed"}
          class:failed={item.status === "failed"}
          class:indeterminate={isActive(item.status) && !item.totalBytes}
        >
          <div class="bar" style="width: {pct}%"></div>
        </div>
        <div class="progress-line">
          <span class="numeric">{progressLabel(item)}</span>
          <span class="numeric muted">
            {formatBytes(item.downloadedBytes)}{item.totalBytes ? ` / ${formatBytes(item.totalBytes)}` : ""}
          </span>
        </div>
      </div>

      <div class="stat-grid">
        <div class="stat">
          <span class="stat-label">Speed</span>
          <span class="stat-value numeric">{isActive(item.status) ? formatSpeed(item.speed) : "—"}</span>
        </div>
        <div class="stat">
          <span class="stat-label">Time left</span>
          <span class="stat-value numeric">{isActive(item.status) ? formatEta(item.etaSecs) : "—"}</span>
        </div>
        <div class="stat">
          <span class="stat-label">Connections</span>
          <span class="stat-value numeric">{item.activeConnections} / {item.connections}</span>
        </div>
        <div class="stat">
          <span class="stat-label">Ranges</span>
          <span class="stat-value">{item.supportsRanges ? "Supported" : "Not supported"}</span>
        </div>
      </div>

      {#if item.error}
        <div class="error-box">{item.error}</div>
      {/if}

      <section class="section">
        <div class="section-label">Location</div>
        <div class="row">
          <span class="row-label">File</span>
          <span class="row-value truncate" title={item.destination}>{item.destination}</span>
          <button
            class="icon-btn"
            type="button"
            title="Show in Explorer"
            aria-label="Show in Explorer"
            onclick={() => run(() => api.openDownloadFolder(item.id))}
          >
            <FolderOpen size={13} strokeWidth={2} />
          </button>
        </div>
        <div class="row">
          <span class="row-label">Source</span>
          <span class="row-value truncate" title={item.url}>{item.url}</span>
          <button
            class="icon-btn"
            type="button"
            title="Copy URL"
            aria-label="Copy URL"
            onclick={() => copyUrl(item.url)}
          >
            <Copy size={13} strokeWidth={2} />
          </button>
        </div>
        {#if item.finalUrl && item.finalUrl !== item.url}
          <div class="row">
            <span class="row-label">Redirect</span>
            <span class="row-value truncate muted" title={item.finalUrl}>{item.finalUrl}</span>
          </div>
        {/if}
      </section>

      <section class="section">
        <div class="section-label">Timeline</div>
        <div class="row">
          <span class="row-label">Added</span>
          <span class="row-value numeric">{formatClock(item.createdAt)}</span>
        </div>
        <div class="row">
          <span class="row-label">Started</span>
          <span class="row-value numeric">{formatClock(item.startedAt)}</span>
        </div>
        <div class="row">
          <span class="row-label">Finished</span>
          <span class="row-value numeric">{formatClock(item.completedAt)}</span>
        </div>
        {#if item.scheduledAt}
          <div class="row">
            <span class="row-label">Scheduled</span>
            <span class="row-value numeric">{formatClock(item.scheduledAt)}</span>
          </div>
        {/if}
      </section>

      <section class="section">
        <div class="section-label">
          Partitions
          <span class="muted numeric">{item.segments.length}</span>
        </div>
        {#if item.segments.length === 0}
          <div class="row">
            <span class="row-value muted">No partition data.</span>
          </div>
        {:else}
          <div class="segments">
            {#each item.segments as segment (segment.index)}
              <div class="segment">
                <span class="segment-index numeric">#{segment.index + 1}</span>
                <div class="progress tiny">
                  <div
                    class="bar"
                    style="width: {segmentPercent(segment)}%"
                    class:done={segment.downloaded >= segment.end - segment.start + 1}
                  ></div>
                </div>
                <span class="segment-pct numeric">{segmentPercent(segment)}%</span>
              </div>
            {/each}
          </div>
        {/if}
      </section>
    </div>

    <footer class="details-actions">
      {#if active}
        <button
          class="btn primary"
          type="button"
          onclick={() => run(() => downloads.pauseSelected())}
        >
          <Pause size={13} strokeWidth={2} />
          Pause
        </button>
      {:else if item.status === "completed"}
        <button class="btn primary" type="button" onclick={() => run(() => api.openDownloadFile(item.id))}>
          <ExternalLink size={13} strokeWidth={2} />
          Open file
        </button>
      {:else}
        <button
          class="btn primary"
          type="button"
          onclick={() => run(() => downloads.resumeSelected())}
        >
          {#if canResume(item.status)}
            <RotateCcw size={13} strokeWidth={2} />
            Resume
          {:else}
            <Play size={13} strokeWidth={2} />
            Start
          {/if}
        </button>
      {/if}
      <button
        class="btn outline"
        type="button"
        onclick={() => run(() => api.openDownloadFolder(item.id))}
      >
        <FolderOpen size={13} strokeWidth={2} />
        Folder
      </button>
      <span class="actions-spacer"></span>
      <button
        class="btn icon-only"
        type="button"
        title="Remove from list"
        aria-label="Remove from list"
        onclick={() => removeItem(item.id)}
      >
        <Trash2 size={13} strokeWidth={2} />
      </button>
    </footer>
  {/if}
</aside>

<style>
  .details {
    display: grid;
    grid-template-rows: var(--header-h) minmax(0, 1fr) auto;
    width: var(--details-w);
    min-width: var(--details-w);
    height: 100%;
    min-height: 0;
    background: var(--bg-sunken);
    border-left: 1px solid var(--border);
  }

  .details-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--header-h);
    padding: 0 var(--space-3) 0 var(--space-4);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .title {
    font-size: var(--fs-11);
    font-weight: 600;
    letter-spacing: 0.01em;
    color: var(--text-secondary);
  }

  .details-empty {
    padding: var(--space-5);
    font-size: var(--fs-12);
    color: var(--text-tertiary);
  }

  .details-body {
    min-height: 0;
    padding: var(--space-4) var(--space-4) var(--space-5);
    overflow-y: auto;
  }

  .file-head {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-1) var(--space-4);
  }

  .file-name {
    font-size: var(--fs-13);
    font-weight: 600;
    line-height: 1.35;
    word-break: break-word;
  }

  .file-meta {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-11);
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--fs-11);
    color: var(--text-secondary);
  }

  .status-pill[data-status="downloading"],
  .status-pill[data-status="connecting"] {
    color: var(--status-active);
  }

  .status-pill[data-status="completed"] {
    color: var(--status-completed);
  }

  .status-pill[data-status="failed"] {
    color: var(--status-failed);
  }

  .status-pill[data-status="paused"] {
    color: var(--status-paused);
  }

  .progress-block {
    padding: 0 var(--space-1) var(--space-4);
  }

  .progress.big {
    height: 6px;
    border-radius: 3px;
  }

  .progress-line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: var(--space-2);
    font-size: var(--fs-11);
  }

  .stat-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1px;
    margin: 0 var(--space-1) var(--space-4);
    background: var(--border);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .stat {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: var(--space-3) var(--space-4);
    background: var(--bg);
  }

  .stat-label {
    font-size: var(--fs-10);
    color: var(--text-tertiary);
  }

  .stat-value {
    font-size: var(--fs-12);
    color: var(--text);
  }

  .error-box {
    margin: 0 var(--space-1) var(--space-4);
    padding: var(--space-3) var(--space-4);
    font-size: var(--fs-11);
    line-height: 1.45;
    color: var(--status-failed);
    background: color-mix(in srgb, var(--status-failed) 9%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-failed) 28%, transparent);
    border-radius: var(--radius-sm);
    word-break: break-word;
  }

  .section {
    margin-bottom: var(--space-4);
    padding: var(--space-2) var(--space-1) 0;
  }

  .section-label {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-2) var(--space-2);
  }

  .section-label .muted {
    font-size: var(--fs-10);
    font-weight: 400;
    letter-spacing: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 24px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
  }

  .row:hover {
    background: var(--hover);
  }

  .row-label {
    flex: none;
    width: 58px;
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .row-value {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-11);
    color: var(--text-secondary);
  }

  .icon-btn {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    padding: 0;
    color: var(--text-tertiary);
    background: transparent;
    border: 0;
    border-radius: 2px;
    cursor: default;
    flex: none;
  }

  .icon-btn:hover {
    color: var(--text);
    background: var(--hover);
  }

  .segments {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 0 var(--space-2);
  }

  .segment {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr) 34px;
    align-items: center;
    gap: var(--space-3);
    height: 18px;
  }

  .segment-index,
  .segment-pct {
    font-size: var(--fs-10);
    color: var(--text-tertiary);
  }

  .segment-pct {
    text-align: right;
  }

  .progress.tiny {
    height: 3px;
    border-radius: 2px;
  }

  .progress.tiny > .bar {
    background: var(--accent);
  }

  .progress.tiny > .bar.done {
    background: var(--status-completed);
  }

  .details-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-top: 1px solid var(--border);
    background: var(--sidebar);
  }

  .actions-spacer {
    flex: 1;
  }
</style>
