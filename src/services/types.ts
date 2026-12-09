// Shapes mirror the Rust DTOs in src-tauri/src/models.rs. Keep both sides in
// sync when a field is added.

export type DownloadStatus =
  | "queued"
  | "connecting"
  | "downloading"
  | "paused"
  | "completed"
  | "failed"
  | "canceled";

export interface Segment {
  index: number;
  start: number;
  end: number;
  downloaded: number;
}

export interface Download {
  id: string;
  url: string;
  finalUrl: string | null;
  fileName: string;
  destination: string;
  directory: string;
  categoryId: number | null;
  category: string | null;
  totalBytes: number | null;
  downloadedBytes: number;
  status: DownloadStatus;
  error: string | null;
  supportsRanges: boolean;
  connections: number;
  activeConnections: number;
  speed: number;
  etaSecs: number | null;
  createdAt: string;
  startedAt: string | null;
  completedAt: string | null;
  scheduledAt: string | null;
  queued: boolean;
  segments: Segment[];
}

export interface Snapshot {
  id: string;
  url: string;
  finalUrl: string;
  fileName: string;
  destination: string;
  status: DownloadStatus;
  totalBytes: number | null;
  downloadedBytes: number;
  speed: number;
  etaSecs: number | null;
  connections: number;
  activeConnections: number;
  supportsRanges: boolean;
  segments: Segment[];
  error: string | null;
}

export type EnginePhase = "started" | "progress" | "state_changed" | "finished";

export interface EngineEvent {
  phase: EnginePhase;
  snapshot: Snapshot;
  checkpoint: boolean;
}

export interface QueueInfo {
  pending: number;
  active: number;
  maxConcurrent: number;
  globalSpeedLimit: number | null;
}

export interface Category {
  id: number;
  name: string;
  extensions: string;
  directory: string | null;
}

export type ThemePreference = "system" | "light" | "dark";

export interface AppSettings {
  downloadDirectory: string;
  maxConcurrent: number;
  maxConnections: number;
  maxTotalConnections: number;
  globalSpeedLimit: number | null;
  theme: ThemePreference;
  startQueuedAutomatically: boolean;
}

export interface Probe {
  url: string;
  finalUrl: string;
  fileName: string;
  contentType: string | null;
  totalBytes: number | null;
  supportsRanges: boolean;
}

export interface AppInfo {
  version: string;
  downloadDirectory: string;
  databasePath: string;
  logDirectory: string;
  os: string;
}

export interface AddDownloadRequest {
  url: string;
  fileName?: string | null;
  directory?: string | null;
  categoryId?: number | null;
  connections?: number | null;
  scheduledAt?: string | null;
  startImmediately?: boolean;
}

export type FilterKey =
  | "all"
  | "downloading"
  | "queued"
  | "paused"
  | "completed"
  | "failed";

export type SortKey =
  | "fileName"
  | "size"
  | "status"
  | "progress"
  | "speed"
  | "eta"
  | "dateAdded";

export interface ColumnState {
  id: string;
  label: string;
  width: number;
  visible: boolean;
  align?: "left" | "right";
  sortKey?: SortKey;
  resizable: boolean;
}
