<script lang="ts">
  import { downloads } from "../stores/downloads.svelte";
  import { formatSpeed } from "../services/format";

  const queue = $derived(downloads.queueInfo);
  const selectedCount = $derived(downloads.selection.length);
</script>

<footer class="statusbar">
  <div class="side">
    <span class="item">
      <span class="dot" class:busy={downloads.activeCount > 0}></span>
      {downloads.activeCount} active
    </span>
    <span class="divider"></span>
    <span class="item numeric" title="Combined speed of all active downloads">
      {formatSpeed(downloads.totalSpeed)}
    </span>
    <span class="divider"></span>
    <span class="item">
      Queue {queue.pending} / {queue.maxConcurrent}
    </span>
    {#if queue.globalSpeedLimit}
      <span class="divider"></span>
      <span class="item muted">Limit {formatSpeed(queue.globalSpeedLimit)}</span>
    {/if}
  </div>

  <div class="side">
    {#if selectedCount > 0}
      <span class="item">{selectedCount} selected</span>
      <span class="divider"></span>
    {/if}
    <span class="item muted">{downloads.visible.length} of {downloads.items.length} items</span>
  </div>
</footer>

<style>
  .statusbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--statusbar-h);
    padding: 0 var(--space-4);
    font-size: var(--fs-11);
    color: var(--text-secondary);
    background: var(--sidebar);
    border-top: 1px solid var(--border);
    user-select: none;
  }

  .side {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .item {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    white-space: nowrap;
  }

  .divider {
    width: 1px;
    height: 12px;
    background: var(--border);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-tertiary);
  }

  .dot.busy {
    background: var(--status-active);
  }
</style>
