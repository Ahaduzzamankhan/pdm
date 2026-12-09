<script lang="ts">
  import { FolderOpen, Gauge, Save } from "lucide-svelte";
  import Dialog from "./Dialog.svelte";
  import { api } from "../services/api";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import type { AppSettings, ThemePreference } from "../services/types";

  let directory = $state(settings.value.downloadDirectory);
  let maxConcurrent = $state(settings.value.maxConcurrent);
  let maxConnections = $state(settings.value.maxConnections);
  let maxTotalConnections = $state(settings.value.maxTotalConnections);
  let limit = $state(
    settings.value.globalSpeedLimit ? String(Math.round(settings.value.globalSpeedLimit / 1024)) : "",
  );
  let theme = $state<ThemePreference>(settings.value.theme);
  let autoStart = $state(settings.value.startQueuedAutomatically);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const limitBytes = $derived.by(() => {
    const value = Number(limit.trim());
    if (!limit.trim() || !Number.isFinite(value) || value <= 0) return null;
    return Math.round(value * 1024);
  });

  async function browse() {
    try {
      const picked = await api.pickDirectory(directory || undefined);
      if (picked) directory = picked;
    } catch (browseFailure) {
      ui.notify(browseFailure instanceof Error ? browseFailure.message : String(browseFailure), "error");
    }
  }

  async function save() {
    busy = true;
    error = null;
    const next: AppSettings = {
      downloadDirectory: directory.trim() || settings.value.downloadDirectory,
      maxConcurrent: clamp(maxConcurrent, 1, 10),
      maxConnections: clamp(maxConnections, 1, 16),
      maxTotalConnections: clamp(maxTotalConnections, 2, 128),
      globalSpeedLimit: limitBytes,
      theme,
      startQueuedAutomatically: autoStart,
    };
    try {
      const saved = await api.saveSettings(next);
      settings.value = saved;
      ui.setPreference(saved.theme);
      ui.closeSettings();
      ui.notify("Settings saved", "success");
    } catch (saveFailure) {
      error = saveFailure instanceof Error ? saveFailure.message : String(saveFailure);
    } finally {
      busy = false;
    }
  }

  function clamp(value: number, min: number, max: number): number {
    if (!Number.isFinite(value)) return min;
    return Math.min(max, Math.max(min, Math.round(value)));
  }

  function reveal(path: string | undefined) {
    if (!path) return;
    void api.revealDirectory(path).catch((revealFailure) => {
      ui.notify(revealFailure instanceof Error ? revealFailure.message : String(revealFailure), "error");
    });
  }
</script>

<Dialog
  title="Settings"
  subtitle="These options apply to new downloads. Running transfers keep their current limits."
  width={568}
  onclose={() => ui.closeSettings()}
>
  <div class="form">
    <label class="field">
      <span>Default download folder</span>
      <div class="row">
        <input class="input mono" type="text" bind:value={directory} spellcheck="false" />
        <button class="btn outline" type="button" onclick={browse}>
          <FolderOpen size={13} strokeWidth={2} />
          Browse
        </button>
      </div>
    </label>

    <div class="grid-3">
      <label class="field">
        <span>Concurrent downloads</span>
        <input class="input" type="number" min="1" max="10" bind:value={maxConcurrent} />
      </label>
      <label class="field">
        <span>Connections per download</span>
        <input class="input" type="number" min="1" max="16" bind:value={maxConnections} />
      </label>
      <label class="field">
        <span>Total connections</span>
        <input class="input" type="number" min="2" max="128" bind:value={maxTotalConnections} />
      </label>
    </div>

    <label class="field">
      <span>Global speed limit (KB/s)</span>
      <div class="row">
        <input class="input" type="number" min="0" step="64" placeholder="No limit" bind:value={limit} />
        <span class="limit-hint">
          <Gauge size={13} strokeWidth={2} />
          {#if limitBytes}
            {Math.round(limitBytes / 1024)} KB/s
          {:else}
            Unlimited
          {/if}
        </span>
      </div>
    </label>

    <div class="grid-2">
      <label class="field">
        <span>Theme</span>
        <select class="input" bind:value={theme}>
          <option value="system">System</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </label>
      <label class="checkbox align-end">
        <input type="checkbox" bind:checked={autoStart} />
        Start queued downloads automatically
      </label>
    </div>

    {#if settings.info}
      <div class="info">
        <div class="info-row">
          <span class="info-label">Version</span>
          <span class="info-value numeric">{settings.info.version} · {settings.info.os}</span>
        </div>
        <div class="info-row">
          <span class="info-label">Database</span>
          <span class="info-value mono truncate" title={settings.info.databasePath}>{settings.info.databasePath}</span>
          <button class="link" type="button" onclick={() => reveal(settings.info?.databasePath)}>Open</button>
        </div>
        <div class="info-row">
          <span class="info-label">Logs</span>
          <span class="info-value mono truncate" title={settings.info.logDirectory}>{settings.info.logDirectory}</span>
          <button class="link" type="button" onclick={() => reveal(settings.info?.logDirectory)}>Open</button>
        </div>
      </div>
    {/if}

    {#if error}
      <div class="error-box">{error}</div>
    {/if}
  </div>

  {#snippet footer()}
    <button class="btn" type="button" onclick={() => ui.closeSettings()}>Cancel</button>
    <button class="btn primary" type="button" disabled={busy} onclick={save}>
      <Save size={13} strokeWidth={2} />
      Save Settings
    </button>
  {/snippet}
</Dialog>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    padding-top: var(--space-2);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .row .input {
    flex: 1;
    min-width: 0;
  }

  .grid-2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-4);
  }

  .grid-3 {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
    gap: var(--space-4);
  }

  .limit-hint {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 104px;
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .align-end {
    align-self: end;
    height: 26px;
  }

  .info {
    padding: var(--space-3) 0 0;
    border-top: 1px solid var(--border);
  }

  .info-row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: 24px;
    font-size: var(--fs-11);
  }

  .info-label {
    flex: none;
    width: 64px;
    color: var(--text-tertiary);
  }

  .info-value {
    flex: 1;
    min-width: 0;
    color: var(--text-secondary);
  }

  .link {
    flex: none;
    padding: 0;
    font-size: var(--fs-11);
    color: var(--accent);
    background: transparent;
    border: 0;
    cursor: default;
  }

  .link:hover {
    text-decoration: underline;
  }

  .error-box {
    padding: var(--space-3) var(--space-4);
    font-size: var(--fs-11);
    line-height: 1.45;
    color: var(--status-failed);
    background: color-mix(in srgb, var(--status-failed) 9%, transparent);
    border: 1px solid color-mix(in srgb, var(--status-failed) 28%, transparent);
    border-radius: var(--radius-sm);
    word-break: break-word;
  }
</style>
