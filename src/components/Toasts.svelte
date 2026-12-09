<script lang="ts">
  import { X } from "lucide-svelte";
  import { ui } from "../stores/ui.svelte";
</script>

{#if ui.toasts.length > 0}
  <div class="toasts" role="status" aria-live="polite">
    {#each ui.toasts as toast (toast.id)}
      <div class="toast" data-tone={toast.tone}>
        <span class="message">{toast.message}</span>
        <button class="close" type="button" aria-label="Dismiss" onclick={() => ui.dismiss(toast.id)}>
          <X size={12} strokeWidth={2} />
        </button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .toasts {
    position: fixed;
    right: var(--space-5);
    bottom: calc(var(--statusbar-h) + var(--space-5));
    z-index: 60;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    max-width: 420px;
  }

  .toast {
    display: flex;
    align-items: flex-start;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    font-size: var(--fs-12);
    color: var(--text);
    background: var(--surface-raised);
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    border-radius: var(--radius-md);
    box-shadow: var(--menu-shadow);
  }

  .toast[data-tone="error"] {
    border-left-color: var(--status-failed);
  }

  .toast[data-tone="success"] {
    border-left-color: var(--status-completed);
  }

  .message {
    flex: 1;
    word-break: break-word;
  }

  .close {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    color: var(--text-tertiary);
    background: transparent;
    border: 0;
    border-radius: 2px;
    cursor: default;
  }

  .close:hover {
    color: var(--text);
    background: var(--hover);
  }
</style>
