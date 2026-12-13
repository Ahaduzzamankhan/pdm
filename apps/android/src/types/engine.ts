/**
 * Typed contract between the React Native UI and the shared Rust engine.
 * Shapes mirror the UniFFI records in `crates/pdm-android-bridge`; the JSON
 * parser in `services/engine.ts` validates every field, so a mismatch shows as
 * a clear error instead of an undefined crash.
 */

export type DownloadStatus =
  | 'queued'
  | 'connecting'
  | 'downloading'
  | 'paused'
  | 'completed'
  | 'failed'
  | 'canceled';

export type DownloadProtocol = 'http' | 'ftp' | 'ftps' | 'sftp' | 'bittorrent' | 'unknown';

export interface DownloadTask {
  id: string;
  url: string;
  fileName: string;
  destination: string;
  protocol: DownloadProtocol;
  status: DownloadStatus;
  totalBytes: number;
  downloadedBytes: number;
  speedBytesPerSec: number;
  etaSecs: number | null;
  connections: number;
  activeConnections: number;
  supportsRanges: boolean;
  error: string | null;
  addedAt: number;
}

export interface DownloadRequest {
  url: string;
  fileName?: string;
  connections?: number;
  speedLimitKbps?: number;
  startNow?: boolean;
}

export interface ProbeResult {
  fileName: string;
  finalUrl: string;
  totalBytes: number;
  supportsRanges: boolean;
  contentType: string | null;
}

export interface EngineInfo {
  version: string;
  apiVersion: number;
  protocols: string[];
  defaultConnections: number;
}

export interface DownloadEvent {
  type: 'progress' | 'state_changed' | 'finished';
  task: DownloadTask;
  /** 0..1; 0 when the size is not known yet. */
  progress: number;
}

/** The public engine surface. Every method maps to real Rust work. */
export interface PDMEngine {
  initialize(): Promise<EngineInfo>;
  addDownload(request: DownloadRequest): Promise<DownloadTask>;
  pauseDownload(id: string): Promise<void>;
  resumeDownload(id: string): Promise<void>;
  cancelDownload(id: string): Promise<void>;
  removeDownload(id: string): Promise<void>;
  clearFinished(): Promise<void>;
  getDownloads(): Promise<DownloadTask[]>;
  probe(url: string): Promise<ProbeResult>;
  setSpeedLimit(kbps: number): Promise<void>;
  getDefaultDirectory(): Promise<string>;
  subscribeToEvents(callback: (event: DownloadEvent) => void): () => void;
  /** Whole-list updates; the native layer already batches them. */
  subscribeToTasks(callback: (tasks: DownloadTask[]) => void): () => void;
}

export const STATUS_LABEL: Record<DownloadStatus, string> = {
  queued: 'Queued',
  connecting: 'Connecting',
  downloading: 'Downloading',
  paused: 'Paused',
  completed: 'Completed',
  failed: 'Failed',
  canceled: 'Canceled',
};

export const PROTOCOL_LABEL: Record<DownloadProtocol, string> = {
  http: 'HTTP',
  ftp: 'FTP',
  ftps: 'FTPS',
  sftp: 'SFTP',
  bittorrent: 'BitTorrent',
  unknown: 'Link',
};

export function isActive(task: DownloadTask): boolean {
  return task.status === 'downloading' || task.status === 'connecting';
}

export function isFinished(task: DownloadTask): boolean {
  return task.status === 'completed' || task.status === 'failed' || task.status === 'canceled';
}
