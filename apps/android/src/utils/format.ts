import type { DownloadTask } from '../types/engine';

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

export function formatBytes(value: number): string {
  if (!Number.isFinite(value) || value <= 0) {
    return '0 B';
  }
  let size = value;
  let unit = 0;
  while (size >= 1024 && unit < UNITS.length - 1) {
    size /= 1024;
    unit += 1;
  }
  const text = unit === 0 || size >= 100 ? size.toFixed(0) : size.toFixed(1);
  return `${text} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSecond: number): string {
  return bytesPerSecond > 0 ? `${formatBytes(bytesPerSecond)}/s` : '—';
}

export function formatEta(seconds: number | null): string {
  if (seconds === null || seconds < 0) {
    return '';
  }
  if (seconds < 60) {
    return `${Math.round(seconds)}s left`;
  }
  if (seconds < 3600) {
    return `${Math.floor(seconds / 60)}m ${Math.round(seconds % 60)}s left`;
  }
  return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}m left`;
}

export function progressOf(task: DownloadTask): number {
  if (task.totalBytes <= 0) {
    return 0;
  }
  return Math.min(1, Math.max(0, task.downloadedBytes / task.totalBytes));
}

export function percentOf(task: DownloadTask): number {
  return Math.round(progressOf(task) * 100);
}

export function extensionOf(fileName: string): string {
  const index = fileName.lastIndexOf('.');
  return index > 0 ? fileName.slice(index + 1).toLowerCase() : '';
}

export function extensionLabel(fileName: string): string {
  const extension = extensionOf(fileName);
  return extension ? extension.slice(0, 4).toUpperCase() : 'FILE';
}

export function hostOf(url: string): string {
  const match = /^[a-z][a-z0-9+.-]*:\/\/(?:[^@/]+@)?([^/:?#]+)/i.exec(url);
  return match?.[1] ?? url;
}

export type CategoryKey =
  | 'videos'
  | 'music'
  | 'documents'
  | 'applications'
  | 'archives'
  | 'other';

export const CATEGORY_LABEL: Record<CategoryKey, string> = {
  videos: 'Videos',
  music: 'Music',
  documents: 'Documents',
  applications: 'Applications',
  archives: 'Archives',
  other: 'Other files',
};

const CATEGORY_EXTENSIONS: Record<Exclude<CategoryKey, 'other'>, string[]> = {
  videos: ['mp4', 'mkv', 'webm', 'mov', 'avi', 'm4v', 'ts'],
  music: ['mp3', 'flac', 'wav', 'ogg', 'm4a', 'opus', 'aac'],
  documents: ['pdf', 'doc', 'docx', 'txt', 'epub', 'xls', 'xlsx', 'ppt', 'pptx', 'csv'],
  applications: ['apk', 'exe', 'msi', 'iso', 'img', 'dmg', 'deb', 'rpm', 'appimage', 'pkg'],
  archives: ['zip', 'tar', 'gz', 'xz', '7z', 'zst', 'bz2', 'rar', 'torrent'],
};

export function categoryOf(fileName: string): CategoryKey {
  const extension = extensionOf(fileName);
  for (const key of Object.keys(CATEGORY_EXTENSIONS) as Array<keyof typeof CATEGORY_EXTENSIONS>) {
    if (CATEGORY_EXTENSIONS[key].includes(extension)) {
      return key;
    }
  }
  return 'other';
}

export function timeAgo(timestamp: number): string {
  if (!timestamp) {
    return '';
  }
  const delta = Math.max(0, Date.now() - timestamp);
  const minutes = Math.floor(delta / 60_000);
  if (minutes < 1) {
    return 'just now';
  }
  if (minutes < 60) {
    return `${minutes}m ago`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return `${hours}h ago`;
  }
  return `${Math.floor(hours / 24)}d ago`;
}

export function truncateMiddle(value: string, max = 42): string {
  if (value.length <= max) {
    return value;
  }
  const half = Math.floor((max - 1) / 2);
  return `${value.slice(0, half)}…${value.slice(value.length - half)}`;
}
