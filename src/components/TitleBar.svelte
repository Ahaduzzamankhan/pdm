<script lang="ts">
  import { api } from "../services/api";

  interface Props {
    maximized?: boolean;
  }

  let { maximized = $bindable(false) }: Props = $props();

  async function minimize() {
    await api.windowMinimize();
  }

  async function toggleMaximize() {
    maximized = await api.windowToggleMaximize();
  }

  async function close() {
    await api.windowClose();
  }
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <svg class="mark" viewBox="0 0 32 32" width="15" height="15" aria-hidden="true">
      <rect width="32" height="32" rx="7" fill="var(--accent)" />
      <path
        d="M16 7.5v9.5"
        stroke="var(--accent-text)"
        stroke-width="2.6"
        stroke-linecap="round"
      />
      <path
        d="M11.8 13.6 16 17.8l4.2-4.2"
        stroke="var(--accent-text)"
        stroke-width="2.6"
        stroke-linecap="round"
        stroke-linejoin="round"
        fill="none"
      />
      <path
        d="M9 22.5h14"
        stroke="var(--accent-text)"
        stroke-width="2.6"
        stroke-linecap="round"
      />
    </svg>
    <span class="app-name">PDM</span>
    <span class="app-subtitle">Public Download Manager</span>
  </div>

  <div class="controls">
    <button class="window-btn" type="button" aria-label="Minimize" onclick={minimize}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
        <path d="M0 5h10" stroke="currentColor" stroke-width="1" />
      </svg>
    </button>
    <button
      class="window-btn"
      type="button"
      aria-label={maximized ? "Restore" : "Maximize"}
      onclick={toggleMaximize}
    >
      {#if maximized}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path
            d="M2.5 2.5V0.5h7v7h-2"
            fill="none"
            stroke="currentColor"
            stroke-width="1"
          />
          <rect
            x="0.5"
            y="2.5"
            width="7"
            height="7"
            fill="none"
            stroke="currentColor"
            stroke-width="1"
          />
        </svg>
      {:else}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <rect
            x="0.5"
            y="0.5"
            width="9"
            height="9"
            fill="none"
            stroke="currentColor"
            stroke-width="1"
          />
        </svg>
      {/if}
    </button>
    <button class="window-btn close" type="button" aria-label="Close" onclick={close}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
        <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" stroke="currentColor" stroke-width="1.1" />
      </svg>
    </button>
  </div>
</header>

<style>
  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--titlebar-h);
    background: var(--sidebar);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding-left: var(--space-4);
    height: 100%;
    flex: 1;
  }

  .mark {
    flex: none;
  }

  .app-name {
    font-size: var(--fs-12);
    font-weight: 600;
    letter-spacing: 0.01em;
    color: var(--text);
  }

  .app-subtitle {
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .controls {
    display: flex;
    height: 100%;
  }

  .window-btn {
    display: grid;
    place-items: center;
    width: 46px;
    height: 100%;
    padding: 0;
    color: var(--text-secondary);
    background: transparent;
    border: 0;
    cursor: default;
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }

  .window-btn:hover {
    background: var(--hover);
    color: var(--text);
  }

  .window-btn:active {
    background: var(--active);
  }

  .window-btn.close:hover {
    background: #c42b1c;
    color: #ffffff;
  }
</style>
