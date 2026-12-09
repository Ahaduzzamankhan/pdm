<script lang="ts">
  import type { Snippet } from "svelte";
  import { X } from "lucide-svelte";

  interface Props {
    title: string;
    subtitle?: string;
    width?: number;
    onclose: () => void;
    children: Snippet;
    footer?: Snippet;
  }

  let { title, subtitle = "", width = 540, onclose, children, footer }: Props = $props();
</script>

<div
  class="backdrop"
  role="presentation"
  onmousedown={(event) => {
    if (event.target === event.currentTarget) onclose();
  }}
>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title} style="width: {width}px">
    <header class="dialog-header">
      <div class="titles">
        <h2>{title}</h2>
        {#if subtitle}<p class="subtitle">{subtitle}</p>{/if}
      </div>
      <button class="btn icon-only" type="button" aria-label="Close" onclick={onclose}>
        <X size={14} strokeWidth={2} />
      </button>
    </header>

    <div class="dialog-body">
      {@render children()}
    </div>

    {#if footer}
      <footer class="dialog-footer">
        {@render footer()}
      </footer>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    background: var(--overlay);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    max-width: calc(100vw - 48px);
    max-height: calc(100vh - 48px);
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.4);
    overflow: hidden;
  }

  .dialog-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-5) var(--space-3);
  }

  h2 {
    font-size: var(--fs-15);
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .subtitle {
    margin-top: var(--space-1);
    font-size: var(--fs-11);
    color: var(--text-secondary);
  }

  .dialog-body {
    padding: 0 var(--space-5) var(--space-5);
    overflow-y: auto;
  }

  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
    background: var(--surface-raised);
    border-top: 1px solid var(--border);
  }
</style>
