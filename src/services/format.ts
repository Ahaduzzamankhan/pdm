import type { Download, DownloadStatus } from "./types";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || Number.isNaN(bytes)) return "—";
  if (bytes <= 0) return "0 B";
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = value >= 100 || unit === 0 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSecond: number): string {
  if (!bytesPerSecond || bytesPerSecond <= 0) return "—";
  return `${formatBytes(bytesPerSecond)}/s`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || seconds <= 0) return "—";
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  if (minutes < 60) return `${minutes}m ${rest.toString().padStart(2, "0")}s`;
  const hours = Math.floor(minutes / 60);
  const remainingMinutes = minutes % 60;
  return `${hours}h ${remainingMinutes.toString().padStart(2, "0")}m`;
}

export function formatDate(iso: string | null | undefined): string {
  if (!iso) return "—";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "—";
  const now = new Date();
  const sameYear = date.getFullYear() === now.getFullYear();
  const formatter = new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    year: sameYear ? undefined : "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  return formatter.format(date);
}

export function formatClock(iso: string | null | undefined): string {
  if (!iso) return "—";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "—";
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

export function progressOf(download: Download): number {
  if (!download.totalBytes || download.totalBytes <= 0) return 0;
  return Math.min(1, Math.max(0, download.downloadedBytes / download.totalBytes));
}

export function progressLabel(download: Download): string {
  if (download.status === "completed") return "100%";
  if (!download.totalBytes) {
    return download.downloadedBytes > 0 ? formatBytes(download.downloadedBytes) : "—";
  }
  return `${Math.floor(progressOf(download) * 100)}%`;
}

export const STATUS_LABEL: Record<DownloadStatus, string> = {
  queued: "Queued",
  connecting: "Connecting",
  downloading: "Downloading",
  paused: "Paused",
  completed: "Completed",
  failed: "Failed",
  canceled: "Canceled",
};

export function statusLabel(status: DownloadStatus): string {
  return STATUS_LABEL[status] ?? status;
}

export function isActive(status: DownloadStatus): boolean {
  return status === "downloading" || status === "connecting";
}

export function canResume(status: DownloadStatus): boolean {
  return status === "paused" || status === "failed" || status === "canceled";
}

export function shortPath(path: string, maxLength = 54): string {
  if (path.length <= maxLength) return path;
  const head = path.slice(0, Math.floor(maxLength / 2) - 2);
  const tail = path.slice(-Math.floor(maxLength / 2));
  return `${head}…${tail}`;
}
