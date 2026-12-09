<script lang="ts">
  import { onMount } from "svelte";
  import AppShell from "../layouts/AppShell.svelte";
  import NewDownloadDialog from "../components/NewDownloadDialog.svelte";
  import SettingsDialog from "../components/SettingsDialog.svelte";
  import Toasts from "../components/Toasts.svelte";
  import { api } from "../services/api";
  import { connectEvents } from "../services/events";
  import { isActive } from "../services/format";
  import { downloads } from "../stores/downloads.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";

  let dispose: (() => void) | null = null;

  onMount(() => {
    let cancelled = false;
    ui.init(settings.value.theme);

    void (async () => {
      try {
        const loaded = await settings.load();
        if (cancelled) return;
        ui.init(loaded.theme);
        await downloads.load();
        if (cancelled) return;
        dispose = await connectEvents({
          onEngine: (event) => downloads.applyEngineEvent(event),
          onQueue: (info) => downloads.applyQueue(info),
        });
      } catch (failure) {
        if (cancelled) return;
        ui.notify(
          `Could not start the download service: ${failure instanceof Error ? failure.message : String(failure)}`,
          "error",
        );
      }
    })();

    return () => {
      cancelled = true;
      dispose?.();
    };
  });

  function inTextField(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
  }

  function focusedIndex(): number {
    const id = downloads.selection[0];
    if (!id) return -1;
    return downloads.visible.findIndex((item) => item.id === id);
  }

  function moveFocus(delta: number) {
    const rows = downloads.visible;
    if (rows.length === 0) return;
    const current = focusedIndex();
    const next = current === -1 ? (delta > 0 ? 0 : rows.length - 1) : current + delta;
    const clamped = Math.min(rows.length - 1, Math.max(0, next));
    const target = rows[clamped];
    downloads.selectOnly(target.id);
    if (!ui.detailsVisible) ui.detailsVisible = true;
    document
      .querySelector(`[data-download-id="${target.id}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }

  function onKeydown(event: KeyboardEvent) {
    const modifier = event.ctrlKey || event.metaKey;
    const typing = inTextField(event.target);

    if (modifier && event.key.toLowerCase() === "n") {
      event.preventDefault();
      ui.openNewDownload();
      return;
    }
    if (modifier && event.key === ",") {
      event.preventDefault();
      ui.openSettings();
      return;
    }
    if (modifier && event.key.toLowerCase() === "f") {
      event.preventDefault();
      (document.getElementById("global-search") as HTMLInputElement | null)?.focus();
      return;
    }

    if (event.key === "Escape") {
      if (ui.newDownloadOpen) ui.closeNewDownload();
      else if (ui.settingsOpen) ui.closeSettings();
      else if (typing) (event.target as HTMLElement).blur();
      else downloads.clearSelection();
      return;
    }

    if (typing || ui.newDownloadOpen || ui.settingsOpen) return;

    if (modifier && event.key.toLowerCase() === "a") {
      event.preventDefault();
      downloads.selectAll();
      return;
    }

    if (event.key === "ArrowDown") {
      event.preventDefault();
      moveFocus(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      moveFocus(-1);
      return;
    }
    if (event.key === "Delete" || event.key === "Backspace") {
      if (downloads.selection.length === 0) return;
      event.preventDefault();
      void downloads.removeSelected(false).catch((failure) => {
        ui.notify(failure instanceof Error ? failure.message : String(failure), "error");
      });
      return;
    }
    if (event.key === "Enter") {
      const item = downloads.focused;
      if (!item) return;
      event.preventDefault();
      if (item.status === "completed") {
        void api.openDownloadFile(item.id).catch((failure) => {
          ui.notify(failure instanceof Error ? failure.message : String(failure), "error");
        });
      } else if (isActive(item.status) || item.status === "queued") {
        void downloads.pauseSelected().catch((failure) => {
          ui.notify(failure instanceof Error ? failure.message : String(failure), "error");
        });
      } else {
        void downloads.resumeSelected().catch((failure) => {
          ui.notify(failure instanceof Error ? failure.message : String(failure), "error");
        });
      }
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<AppShell />

{#if ui.newDownloadOpen}
  <NewDownloadDialog />
{/if}

{#if ui.settingsOpen}
  <SettingsDialog />
{/if}

<Toasts />

