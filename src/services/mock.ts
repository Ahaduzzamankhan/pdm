// Development-only fake backend. It lets the interface run in a plain browser
// (bun run dev) for layout work; the real application always talks to Rust.
import type {
  AddDownloadRequest,
  AppInfo,
  AppSettings,
  Category,
  Download,
  EngineEvent,
  Probe,
  QueueInfo,
  Snapshot,
} from "./types";

const listeners = new Set<(event: EngineEvent) => void>();
const queueListeners = new Set<(info: QueueInfo) => void>();

const CATEGORIES: Category[] = [
  { id: 1, name: "Documents", extensions: "pdf,doc,docx", directory: null },
  { id: 2, name: "Music", extensions: "mp3,flac", directory: null },
  { id: 3, name: "Video", extensions: "mp4,mkv", directory: null },
  { id: 4, name: "Programs", extensions: "exe,msi", directory: null },
  { id: 5, name: "Compressed", extensions: "zip,7z", directory: null },
  { id: 6, name: "Images", extensions: "png,jpg", directory: null },
  { id: 7, name: "Other", extensions: "", directory: null },
];

const now = Date.now();
const iso = (offsetMs: number) => new Date(now - offsetMs).toISOString();

function sample(
  id: string,
  fileName: string,
  status: Download["status"],
  total: number | null,
  downloaded: number,
  extra: Partial<Download> = {},
): Download {
  return {
    id,
    url: `https://mirror.example.net/releases/${fileName}`,
    finalUrl: `https://mirror.example.net/releases/${fileName}`,
    fileName,
    destination: `C:\\Users\\Public\\Downloads\\PDM\\${fileName}`,
    directory: "C:\\Users\\Public\\Downloads\\PDM",
    categoryId: 4,
    category: "Programs",
    totalBytes: total,
    downloadedBytes: downloaded,
    status,
    error: null,
    supportsRanges: true,
    connections: 8,
    activeConnections: status === "downloading" ? 8 : 0,
    speed: 0,
    etaSecs: null,
    createdAt: iso(1000 * 60 * 24),
    startedAt: iso(1000 * 60 * 22),
    completedAt: status === "completed" ? iso(1000 * 60 * 12) : null,
    scheduledAt: null,
    queued: status === "queued",
    segments: [],
    ...extra,
  };
}

let items: Download[] = [
  sample("mock-1", "ubuntu-24.04.2-desktop-amd64.iso", "downloading", 5_368_709_120, 2_147_483_648),
  sample("mock-2", "blender-4.3.2-windows-x64.msi", "downloading", 337_641_472, 96_468_992, {
    connections: 4,
    activeConnections: 4,
    category: "Programs",
  }),
  sample("mock-3", "node-v22.14.0-x64.msi", "paused", 31_457_280, 21_233_664, {
    category: "Programs",
    categoryId: 4,
  }),
  sample("mock-4", "annual-report-2026.pdf", "completed", 8_912_896, 8_912_896, {
    category: "Documents",
    categoryId: 1,
    supportsRanges: false,
    connections: 1,
  }),
  sample("mock-5", "documentary-4k.mkv", "queued", 4_294_967_296, 0, {
    category: "Video",
    categoryId: 3,
    connections: 6,
    activeConnections: 0,
  }),
  sample("mock-6", "legacy-driver.exe", "failed", 12_582_912, 3_145_728, {
    category: "Programs",
    error: "server returned HTTP 404 for https://mirror.example.net/releases/legacy-driver.exe",
    connections: 1,
    activeConnections: 0,
  }),
  sample("mock-7", "photo-library.zip", "completed", 734_003_200, 734_003_200, {
    category: "Compressed",
    categoryId: 5,
    connections: 8,
  }),
];

let settings: AppSettings = {
  downloadDirectory: "C:\\Users\\Public\\Downloads\\PDM",
  maxConcurrent: 3,
  maxConnections: 8,
  maxTotalConnections: 24,
  globalSpeedLimit: null,
  theme: "dark",
  startQueuedAutomatically: true,
};

function toSnapshot(item: Download): Snapshot {
  return {
    id: item.id,
    url: item.url,
    finalUrl: item.finalUrl ?? item.url,
    fileName: item.fileName,
    destination: item.destination,
    status: item.status,
    totalBytes: item.totalBytes,
    downloadedBytes: item.downloadedBytes,
    speed: item.speed,
    etaSecs: item.etaSecs,
    connections: item.connections,
    activeConnections: item.activeConnections,
    supportsRanges: item.supportsRanges,
    segments: item.segments,
    error: item.error,
  };
}

function emit(item: Download, phase: EngineEvent["phase"]) {
  const event: EngineEvent = {
    phase,
    snapshot: toSnapshot(item),
    checkpoint: phase !== "progress",
  };
  for (const listener of listeners) listener(event);
}

function emitQueue() {
  const info: QueueInfo = {
    pending: items.filter((item) => item.status === "queued").length,
    active: items.filter((item) => item.status === "downloading" || item.status === "connecting").length,
    maxConcurrent: settings.maxConcurrent,
    globalSpeedLimit: settings.globalSpeedLimit,
  };
  for (const listener of queueListeners) listener(info);
}

let timer: ReturnType<typeof setInterval> | null = null;

function startSimulation() {
  if (timer !== null) return;
  timer = setInterval(() => {
    let changed = false;
    for (const item of items) {
      if (item.status !== "downloading" || !item.totalBytes) continue;
      const perTick = 9_000_000 + Math.random() * 6_000_000;
      item.downloadedBytes = Math.min(item.totalBytes, item.downloadedBytes + perTick);
      item.speed = Math.round(perTick * 2);
      item.etaSecs = Math.max(
        0,
        Math.round((item.totalBytes - item.downloadedBytes) / Math.max(1, item.speed)),
      );
      if (item.downloadedBytes >= item.totalBytes) {
        item.status = "completed";
        item.completedAt = new Date().toISOString();
        item.speed = 0;
        item.etaSecs = null;
        item.activeConnections = 0;
        emit(item, "finished");
        emitQueue();
      } else {
        emit(item, "progress");
      }
      changed = true;
    }
    if (!changed && items.some((item) => item.status === "queued")) {
      // Promote one queued item when a slot is free.
      const active = items.filter(
        (item) => item.status === "downloading" || item.status === "connecting",
      ).length;
      if (active < settings.maxConcurrent) {
        const next = items.find((item) => item.status === "queued");
        if (next) {
          next.status = "downloading";
          next.queued = false;
          next.activeConnections = next.connections;
          emit(next, "started");
          emitQueue();
        }
      }
    }
  }, 500);
}

export const mockBackend = {
  async listDownloads(): Promise<Download[]> {
    startSimulation();
    return items.map((item) => ({ ...item }));
  },

  async getDownload(id: string): Promise<Download | null> {
    const item = items.find((entry) => entry.id === id);
    return item ? { ...item } : null;
  },

  async probeUrl(url: string): Promise<Probe> {
    await new Promise((resolve) => setTimeout(resolve, 350));
    const name = decodeURIComponent(url.split("/").pop() || "download.bin").split("?")[0];
    return {
      url,
      finalUrl: url,
      fileName: name || "download.bin",
      contentType: "application/octet-stream",
      totalBytes: 248_512_000,
      supportsRanges: true,
    };
  },

  async addDownload(request: AddDownloadRequest): Promise<Download> {
    const probe = await this.probeUrl(request.url);
    const fileName = request.fileName?.trim() || probe.fileName;
    const item = sample(
      `mock-${Math.random().toString(36).slice(2, 8)}`,
      fileName,
      "downloading",
      probe.totalBytes,
      0,
      {
        category: CATEGORIES.find((category) => category.id === request.categoryId)?.name ?? "Other",
        categoryId: request.categoryId ?? 7,
        connections: request.connections ?? settings.maxConnections,
        activeConnections: request.connections ?? settings.maxConnections,
        destination: `${request.directory ?? settings.downloadDirectory}\\${fileName}`,
        directory: request.directory ?? settings.downloadDirectory,
        createdAt: new Date().toISOString(),
        startedAt: new Date().toISOString(),
      },
    );
    if (request.scheduledAt) {
      item.status = "queued";
      item.queued = true;
      item.scheduledAt = request.scheduledAt;
      item.activeConnections = 0;
    }
    items = [item, ...items];
    emit(item, "started");
    emitQueue();
    return { ...item };
  },

  async startDownloads(ids: string[]): Promise<void> {
    for (const id of ids) {
      const item = items.find((entry) => entry.id === id);
      if (!item) continue;
      item.status = "downloading";
      item.queued = false;
      item.error = null;
      item.activeConnections = item.connections;
      emit(item, "started");
    }
    emitQueue();
  },

  async pauseDownloads(ids: string[]): Promise<void> {
    for (const id of ids) {
      const item = items.find((entry) => entry.id === id);
      if (!item) continue;
      item.status = "paused";
      item.speed = 0;
      item.etaSecs = null;
      item.activeConnections = 0;
      emit(item, "finished");
    }
    emitQueue();
  },

  async cancelDownloads(ids: string[]): Promise<void> {
    for (const id of ids) {
      const item = items.find((entry) => entry.id === id);
      if (!item) continue;
      item.status = "canceled";
      item.speed = 0;
      item.activeConnections = 0;
      emit(item, "finished");
    }
    emitQueue();
  },

  async removeDownloads(ids: string[]): Promise<void> {
    items = items.filter((item) => !ids.includes(item.id));
    emitQueue();
  },

  async openDownloadFolder(): Promise<void> {},
  async openDownloadFile(): Promise<void> {},
  async revealDirectory(): Promise<void> {},
  async pickDirectory(): Promise<string | null> {
    return "C:\\Users\\Public\\Downloads\\PDM";
  },

  async getSettings(): Promise<AppSettings> {
    return { ...settings };
  },

  async saveSettings(next: AppSettings): Promise<AppSettings> {
    settings = { ...next };
    emitQueue();
    return { ...settings };
  },

  async listCategories(): Promise<Category[]> {
    return CATEGORIES;
  },

  async appInfo(): Promise<AppInfo> {
    return {
      version: "0.1.0",
      downloadDirectory: settings.downloadDirectory,
      databasePath: "C:\\Users\\Public\\AppData\\Roaming\\app.pdm.desktop\\pdm.db",
      logDirectory: "C:\\Users\\Public\\AppData\\Local\\app.pdm.desktop\\logs",
      os: "windows",
    };
  },
};

export function subscribeMock(
  onEngine: (event: EngineEvent) => void,
  onQueue: (info: QueueInfo) => void,
): () => void {
  listeners.add(onEngine);
  queueListeners.add(onQueue);
  startSimulation();
  emitQueue();
  return () => {
    listeners.delete(onEngine);
    queueListeners.delete(onQueue);
  };
}
