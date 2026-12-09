import { api } from "../services/api";
import { isActive, progressOf } from "../services/format";
import type {
  Download,
  DownloadStatus,
  EngineEvent,
  FilterKey,
  QueueInfo,
  SortKey,
} from "../services/types";

const STATUS_ORDER: Record<DownloadStatus, number> = {
  downloading: 0,
  connecting: 1,
  queued: 2,
  paused: 3,
  failed: 4,
  canceled: 5,
  completed: 6,
};

class DownloadsStore {
  items = $state<Download[]>([]);
  selection = $state<string[]>([]);
  filter = $state<FilterKey>("all");
  categoryFilter = $state<number | null>(null);
  search = $state("");
  sortKey = $state<SortKey>("dateAdded");
  sortDir = $state<"asc" | "desc">("desc");
  loading = $state(true);
  queueInfo = $state<QueueInfo>({
    pending: 0,
    active: 0,
    maxConcurrent: 3,
    globalSpeedLimit: null,
  });

  visible = $derived.by(() => {
    const needle = this.search.trim().toLowerCase();
    const filtered = this.items.filter((item) => {
      if (this.categoryFilter !== null && item.categoryId !== this.categoryFilter) return false;
      switch (this.filter) {
        case "downloading":
          if (!isActive(item.status)) return false;
          break;
        case "queued":
          if (item.status !== "queued") return false;
          break;
        case "paused":
          if (item.status !== "paused" && item.status !== "canceled") return false;
          break;
        case "completed":
          if (item.status !== "completed") return false;
          break;
        case "failed":
          if (item.status !== "failed") return false;
          break;
        default:
          break;
      }
      if (!needle) return true;
      return (
        item.fileName.toLowerCase().includes(needle) ||
        item.url.toLowerCase().includes(needle) ||
        item.destination.toLowerCase().includes(needle)
      );
    });

    const direction = this.sortDir === "asc" ? 1 : -1;
    const key = this.sortKey;
    return filtered.sort((a, b) => {
      let result = 0;
      switch (key) {
        case "fileName":
          result = a.fileName.localeCompare(b.fileName, undefined, { sensitivity: "base" });
          break;
        case "size":
          result = (a.totalBytes ?? -1) - (b.totalBytes ?? -1);
          break;
        case "status":
          result = STATUS_ORDER[a.status] - STATUS_ORDER[b.status];
          break;
        case "progress":
          result = progressOf(a) - progressOf(b);
          break;
        case "speed":
          result = a.speed - b.speed;
          break;
        case "eta":
          result = (a.etaSecs ?? Number.MAX_SAFE_INTEGER) - (b.etaSecs ?? Number.MAX_SAFE_INTEGER);
          break;
        case "dateAdded":
        default:
          result = a.createdAt.localeCompare(b.createdAt);
          break;
      }
      if (result === 0) result = a.id.localeCompare(b.id);
      return result * direction;
    });
  });

  counts = $derived.by(() => {
    const base = {
      all: this.items.length,
      downloading: 0,
      queued: 0,
      paused: 0,
      completed: 0,
      failed: 0,
    };
    for (const item of this.items) {
      if (isActive(item.status)) base.downloading += 1;
      else if (item.status === "queued") base.queued += 1;
      else if (item.status === "paused" || item.status === "canceled") base.paused += 1;
      else if (item.status === "completed") base.completed += 1;
      else if (item.status === "failed") base.failed += 1;
    }
    return base;
  });

  categoryCounts = $derived.by(() => {
    const map = new Map<number, number>();
    for (const item of this.items) {
      if (item.categoryId === null) continue;
      map.set(item.categoryId, (map.get(item.categoryId) ?? 0) + 1);
    }
    return map;
  });

  selectedItems = $derived.by(() => {
    const ids = new Set(this.selection);
    return this.items.filter((item) => ids.has(item.id));
  });

  focused = $derived.by(() => this.selectedItems[0] ?? null);

  activeCount = $derived.by(
    () => this.items.filter((item) => isActive(item.status)).length,
  );

  totalSpeed = $derived.by(() =>
    this.items.reduce((total, item) => total + (isActive(item.status) ? item.speed : 0), 0),
  );

  async load() {
    try {
      this.items = await api.listDownloads();
      const ids = new Set(this.items.map((item) => item.id));
      this.selection = this.selection.filter((id) => ids.has(id));
    } finally {
      this.loading = false;
    }
  }

  applyQueue(info: QueueInfo) {
    this.queueInfo = info;
  }

  applyEngineEvent(event: EngineEvent) {
    const snapshot = event.snapshot;
    const index = this.items.findIndex((item) => item.id === snapshot.id);
    if (index === -1) {
      if (event.phase === "started" || event.phase === "finished") void this.load();
      return;
    }
    const current = this.items[index];
    this.items[index] = {
      ...current,
      status: snapshot.status,
      totalBytes: snapshot.totalBytes,
      downloadedBytes: snapshot.downloadedBytes,
      speed: snapshot.speed,
      etaSecs: snapshot.etaSecs,
      error: snapshot.error,
      supportsRanges: snapshot.supportsRanges,
      connections: snapshot.connections,
      activeConnections: snapshot.activeConnections,
      segments: snapshot.segments,
      queued: snapshot.status === "queued",
      scheduledAt: snapshot.status === "queued" ? current.scheduledAt : null,
      completedAt:
        snapshot.status === "completed"
          ? (current.completedAt ?? new Date().toISOString())
          : current.completedAt,
    };
  }

  merge(downloads: Download[]) {
    for (const download of downloads) {
      const index = this.items.findIndex((item) => item.id === download.id);
      if (index === -1) this.items = [download, ...this.items];
      else this.items[index] = download;
    }
  }

  setFilter(filter: FilterKey) {
    this.filter = filter;
    this.categoryFilter = null;
    this.selection = [];
  }

  setCategory(categoryId: number) {
    this.filter = "all";
    this.categoryFilter = categoryId;
    this.selection = [];
  }

  setSort(key: SortKey) {
    if (this.sortKey === key) {
      this.sortDir = this.sortDir === "asc" ? "desc" : "asc";
    } else {
      this.sortKey = key;
      this.sortDir = key === "fileName" ? "asc" : "desc";
    }
  }

  isSelected(id: string): boolean {
    return this.selection.includes(id);
  }

  selectOnly(id: string) {
    this.selection = [id];
  }

  toggle(id: string) {
    this.selection = this.isSelected(id)
      ? this.selection.filter((value) => value !== id)
      : [...this.selection, id];
  }

  selectAll() {
    this.selection = this.visible.map((item) => item.id);
  }

  clearSelection() {
    this.selection = [];
  }

  selectRange(fromId: string, toId: string) {
    const rows = this.visible;
    const from = rows.findIndex((item) => item.id === fromId);
    const to = rows.findIndex((item) => item.id === toId);
    if (from === -1 || to === -1) return;
    const [start, end] = from < to ? [from, to] : [to, from];
    this.selection = rows.slice(start, end + 1).map((item) => item.id);
  }

  async pauseSelected() {
    const ids = this.selectedItems
      .filter((item) => isActive(item.status) || item.status === "queued")
      .map((item) => item.id);
    if (ids.length === 0) return;
    this.merge(await api.pauseDownloads(ids));
  }

  async resumeSelected() {
    const ids = this.selectedItems
      .filter(
        (item) =>
          item.status === "paused" ||
          item.status === "failed" ||
          item.status === "canceled" ||
          item.status === "queued",
      )
      .map((item) => item.id);
    if (ids.length === 0) return;
    this.merge(await api.startDownloads(ids));
  }

  async cancelSelected() {
    const ids = this.selectedItems
      .filter((item) => isActive(item.status) || item.status === "queued")
      .map((item) => item.id);
    if (ids.length === 0) return;
    this.merge(await api.cancelDownloads(ids));
  }

  async removeSelected(deleteFiles: boolean) {
    const ids = [...this.selection];
    if (ids.length === 0) return;
    await api.removeDownloads(ids, deleteFiles);
    this.items = this.items.filter((item) => !ids.includes(item.id));
    this.selection = [];
  }

  async removeOne(id: string, deleteFiles: boolean) {
    await api.removeDownloads([id], deleteFiles);
    this.items = this.items.filter((item) => item.id !== id);
    this.selection = this.selection.filter((value) => value !== id);
  }
}

export const downloads = new DownloadsStore();
