<script lang="ts">
  import { List, Download, CircleCheck, Pause, Clock, TriangleAlert } from "lucide-svelte";
  import { downloads } from "../stores/downloads.svelte";
  import { settings } from "../stores/settings.svelte";
  import type { FilterKey } from "../services/types";

  const items: { key: FilterKey; label: string; icon: typeof List }[] = [
    { key: "all", label: "All Downloads", icon: List },
    { key: "downloading", label: "Downloading", icon: Download },
    { key: "queued", label: "Queue", icon: Clock },
    { key: "paused", label: "Paused", icon: Pause },
    { key: "completed", label: "Completed", icon: CircleCheck },
    { key: "failed", label: "Failed", icon: TriangleAlert },
  ];

  const CATEGORY_COLORS: Record<string, string> = {
    Documents: "#5b7fa6",
    Music: "#7a6b9e",
    Video: "#9a7b4f",
    Programs: "#4f8a6b",
    Compressed: "#8f6b6b",
    Images: "#5c8a8f",
    Other: "#8a8a8a",
  };

  function countFor(key: FilterKey): number {
    return downloads.counts[key] ?? 0;
  }

  function categoryColor(name: string): string {
    return CATEGORY_COLORS[name] ?? "#8a8a8a";
  }
</script>

<aside class="sidebar">
  <nav class="group" aria-label="Downloads">
    {#each items as item (item.key)}
      <button
        type="button"
        class="nav-item"
        class:active={downloads.filter === item.key && downloads.categoryFilter === null}
        onclick={() => downloads.setFilter(item.key)}
      >
        <item.icon size={14} strokeWidth={1.9} />
        <span class="label">{item.label}</span>
        {#if countFor(item.key) > 0}
          <span class="count numeric">{countFor(item.key)}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <div class="group">
    <div class="section-label group-title">Categories</div>
    {#each settings.categories as category (category.id)}
      <button
        type="button"
        class="nav-item"
        class:active={downloads.categoryFilter === category.id}
        onclick={() => downloads.setCategory(category.id)}
      >
        <span class="cat-dot" style="background: {categoryColor(category.name)}"></span>
        <span class="label">{category.name}</span>
        {#if (downloads.categoryCounts.get(category.id) ?? 0) > 0}
          <span class="count numeric">{downloads.categoryCounts.get(category.id)}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div class="sidebar-footer">
    <span class="version">
      {#if settings.info}PDM {settings.info.version}{:else}PDM{/if}
    </span>
  </div>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    width: var(--sidebar-w);
    min-width: var(--sidebar-w);
    height: 100%;
    padding: var(--space-2) 0 var(--space-2);
    overflow-y: auto;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
    user-select: none;
  }

  .group {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 0 var(--space-2);
  }

  .group + .group {
    margin-top: var(--space-5);
  }

  .group-title {
    padding: var(--space-2) var(--space-3) var(--space-1);
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: 27px;
    padding: 0 var(--space-3);
    font-size: var(--fs-12);
    color: var(--text);
    text-align: left;
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: default;
  }

  .nav-item:hover {
    background: var(--hover);
  }

  .nav-item :global(svg) {
    color: var(--text-secondary);
    flex: none;
  }

  .nav-item.active {
    background: var(--accent-soft);
    color: var(--text);
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .nav-item.active :global(svg) {
    color: var(--accent);
  }

  .label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .cat-dot {
    width: 7px;
    height: 7px;
    margin: 0 3px;
    border-radius: 50%;
    flex: none;
  }

  .sidebar-footer {
    margin-top: auto;
    padding: var(--space-3) var(--space-4) 0;
    font-size: var(--fs-10);
    color: var(--text-tertiary);
  }
</style>
