<script lang="ts">
  import { onMount } from "svelte";
  import { Link2, FolderOpen, LoaderCircle, Plus } from "lucide-svelte";
  import Dialog from "./Dialog.svelte";
  import { api } from "../services/api";
  import { formatBytes } from "../services/format";
  import { downloads } from "../stores/downloads.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import type { Probe } from "../services/types";

  let url = $state("");
  let fileName = $state("");
  let directory = $state(settings.value.downloadDirectory);
  let categoryId = $state<number | null>(null);
  let connections = $state(settings.value.maxConnections);
  let scheduledAt = $state("");
  let startNow = $state(true);
  let busy = $state(false);
  let probing = $state(false);
  let probe = $state<Probe | null>(null);
  let probeError = $state<string | null>(null);
  let error = $state<string | null>(null);
  let urlInput: HTMLInputElement | undefined = $state();

  onMount(() => {
    urlInput?.focus();
  });

  const urlValid = $derived(isValidUrl(url));
  const scheduled = $derived(scheduledAt.trim().length > 0);

  function isValidUrl(value: string): boolean {
    const trimmed = value.trim();
    if (!trimmed) return false;
    try {
      const parsed = new URL(trimmed);
      return parsed.protocol === "http:" || parsed.protocol === "https:";
    } catch {
      return false;
    }
  }

  async function runProbe() {
    if (!urlValid || probing) return;
    probing = true;
    probeError = null;
    try {
      const result = await api.probeUrl(url.trim());
      probe = result;
      if (!fileName.trim()) fileName = result.fileName;
      for (const category of settings.categories) {
        const extensions = category.extensions
          .split(",")
          .map((value) => value.trim().toLowerCase())
          .filter(Boolean);
        const extension = result.fileName.split(".").pop()?.toLowerCase() ?? "";
        if (extensions.includes(extension)) {
          categoryId = category.id;
          break;
        }
      }
    } catch (probeFailure) {
      probe = null;
      probeError = probeFailure instanceof Error ? probeFailure.message : String(probeFailure);
    } finally {
      probing = false;
    }
  }

  async function browse() {
    try {
      const picked = await api.pickDirectory(directory || undefined);
      if (picked) directory = picked;
    } catch (browseFailure) {
      ui.notify(browseFailure instanceof Error ? browseFailure.message : String(browseFailure), "error");
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    if (!urlValid) {
      error = "Enter a valid http:// or https:// link.";
      return;
    }
    busy = true;
    try {
      const created = await api.addDownload({
        url: url.trim(),
        fileName: fileName.trim() || null,
        directory: directory.trim() || null,
        categoryId,
        connections,
        scheduledAt: scheduled ? new Date(scheduledAt).toISOString() : null,
        startImmediately: scheduled ? false : startNow,
      });
      downloads.merge([created]);
      downloads.selectOnly(created.id);
      ui.closeNewDownload();
      ui.notify(scheduled ? "Download scheduled" : "Download added", "success");
    } catch (submitFailure) {
      error = submitFailure instanceof Error ? submitFailure.message : String(submitFailure);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  title="New Download"
  subtitle="PDM checks the link first, then splits the file across parallel connections."
  width={600}
  onclose={() => ui.closeNewDownload()}
>
  <form id="new-download-form" class="form" onsubmit={submit}>
    <label class="field">
      <span>URL</span>
      <div class="url-row">
        <input
          class="input mono"
          type="text"
          bind:value={url}
          placeholder="https://example.com/file.zip"
          autocomplete="off"
          spellcheck="false"
          bind:this={urlInput}
          onblur={() => {
            if (urlValid && !probe && !probing) void runProbe();
          }}
        />
        <button class="btn outline" type="button" disabled={!urlValid || probing} onclick={runProbe}>
          {#if probing}
            <LoaderCircle size={13} strokeWidth={2} class="spin" />
            Checking
          {:else}
            <Link2 size={13} strokeWidth={2} />
            Check
          {/if}
        </button>
      </div>
    </label>

    {#if probeError}
      <p class="note error">{probeError}</p>
    {:else if probe}
      <p class="note">
        {formatBytes(probe.totalBytes)} · {probe.contentType ?? "unknown type"} ·
        {probe.supportsRanges ? "resumable" : "single connection only"}
      </p>
    {/if}

    <label class="field">
      <span>File name</span>
      <input class="input" type="text" bind:value={fileName} placeholder="Use the name from the server" />
    </label>

    <label class="field">
      <span>Save to</span>
      <div class="url-row">
        <input class="input mono" type="text" bind:value={directory} spellcheck="false" />
        <button class="btn outline" type="button" onclick={browse}>
          <FolderOpen size={13} strokeWidth={2} />
          Browse
        </button>
      </div>
    </label>

    <div class="grid-3">
      <label class="field">
        <span>Category</span>
        <select class="input" bind:value={categoryId}>
          <option value={null}>Automatic</option>
          {#each settings.categories as category (category.id)}
            <option value={category.id}>{category.name}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span>Connections</span>
        <select class="input" bind:value={connections}>
          {#each [1, 2, 3, 4, 6, 8, 10, 12, 16] as value (value)}
            <option value={value}>{value}</option>
          {/each}
        </select>
      </label>

      <label class="field">
        <span>Start at (optional)</span>
        <input class="input" type="datetime-local" bind:value={scheduledAt} />
      </label>
    </div>

    <label class="checkbox" class:disabled={scheduled}>
      <input type="checkbox" bind:checked={startNow} disabled={scheduled} />
      Start immediately
      {#if scheduled}<span class="tertiary">(scheduled downloads wait in the queue)</span>{/if}
    </label>

    {#if error}
      <div class="error-box">{error}</div>
    {/if}
  </form>

  {#snippet footer()}
    <button class="btn" type="button" onclick={() => ui.closeNewDownload()}>Cancel</button>
    <button class="btn primary" type="submit" form="new-download-form" disabled={busy || !urlValid}>
      {#if busy}
        <LoaderCircle size={13} strokeWidth={2} class="spin" />
        Adding
      {:else}
        <Plus size={14} strokeWidth={2.2} />
        Add Download
      {/if}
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

  .url-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .url-row .input {
    flex: 1;
    min-width: 0;
  }

  .grid-3 {
    display: grid;
    grid-template-columns: 1fr 96px 1.1fr;
    gap: var(--space-4);
  }

  .note {
    margin-top: calc(var(--space-5) * -1 + 2px);
    font-size: var(--fs-11);
    color: var(--text-tertiary);
  }

  .note.error {
    color: var(--status-failed);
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

  .checkbox.disabled {
    color: var(--text-tertiary);
  }

  :global(.spin) {
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
