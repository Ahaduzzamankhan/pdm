import { NativeEventEmitter, NativeModules } from 'react-native';

import type {
  DownloadEvent,
  DownloadProtocol,
  DownloadRequest,
  DownloadStatus,
  DownloadTask,
  EngineInfo,
  PDMEngine,
  ProbeResult,
} from '../types/engine';

/**
 * The bridge. It only converts JSON and promises; every decision about bytes,
 * connections, retries and resume belongs to the Rust engine.
 */

type NativePdmEngine = {
  initialize(): Promise<string>;
  getDownloads(): Promise<string>;
  addDownload(
    url: string,
    fileName: string | null,
    connections: number,
    speedLimitKbps: number,
    startNow: boolean,
  ): Promise<string | null>;
  pauseDownload(id: string): Promise<string | null>;
  resumeDownload(id: string): Promise<string | null>;
  cancelDownload(id: string): Promise<string | null>;
  removeDownload(id: string): Promise<boolean>;
  clearFinished(): Promise<boolean>;
  probeUrl(url: string): Promise<string>;
  setSpeedLimit(kbps: number): void;
  getDefaultDirectory(): Promise<string>;
  getSetting(key: string, fallback: string): Promise<string>;
  setSetting(key: string, value: string): Promise<boolean>;
  setWifiOnly(enabled: boolean): void;
  hasNotificationPermission(): Promise<boolean>;
  requestNotificationPermission(): void;
  addListener(eventName: string): void;
  removeListeners(count: number): void;
};

const TASKS_EVENT = 'PDM_DOWNLOADS_CHANGED';

const nativeModule = NativeModules.PdmEngine as NativePdmEngine | undefined;

function native(): NativePdmEngine {
  if (!nativeModule) {
    throw new Error('The PDM engine module is not loaded in this build.');
  }
  return nativeModule;
}

const STATUSES: DownloadStatus[] = [
  'queued',
  'connecting',
  'downloading',
  'paused',
  'completed',
  'failed',
  'canceled',
];

const PROTOCOLS: DownloadProtocol[] = ['http', 'ftp', 'ftps', 'sftp', 'bittorrent', 'unknown'];

function asNumber(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function asOptionalNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function asBoolean(value: unknown, fallback = false): boolean {
  return typeof value === 'boolean' ? value : fallback;
}

function parseTask(raw: unknown): DownloadTask {
  if (typeof raw !== 'object' || raw === null) {
    throw new Error('The engine returned a malformed task.');
  }
  const value = raw as Record<string, unknown>;
  const status = asString(value.status, 'queued') as DownloadStatus;
  const protocol = asString(value.protocol, 'unknown') as DownloadProtocol;
  return {
    id: asString(value.id),
    url: asString(value.url),
    fileName: asString(value.fileName, 'download'),
    destination: asString(value.destination),
    protocol: PROTOCOLS.includes(protocol) ? protocol : 'unknown',
    status: STATUSES.includes(status) ? status : 'queued',
    totalBytes: asNumber(value.totalBytes),
    downloadedBytes: asNumber(value.downloadedBytes),
    speedBytesPerSec: asNumber(value.speedBytesPerSec),
    etaSecs: asOptionalNumber(value.etaSecs),
    connections: asNumber(value.connections),
    activeConnections: asNumber(value.activeConnections),
    supportsRanges: asBoolean(value.supportsRanges, true),
    error: typeof value.error === 'string' && value.error.length > 0 ? value.error : null,
    addedAt: asNumber(value.addedAt),
  };
}

function parseTasks(raw: string): DownloadTask[] {
  const parsed: unknown = JSON.parse(raw);
  if (!Array.isArray(parsed)) {
    throw new Error('The engine returned a malformed task list.');
  }
  return parsed.map(parseTask);
}

function parseInfo(raw: string): EngineInfo {
  const value = JSON.parse(raw) as Record<string, unknown>;
  const protocols = Array.isArray(value.protocols)
    ? value.protocols.filter((item): item is string => typeof item === 'string')
    : [];
  return {
    version: asString(value.version, '0.0.0'),
    apiVersion: asNumber(value.apiVersion),
    protocols,
    defaultConnections: asNumber(value.defaultConnections),
  };
}

function parseProbe(raw: string): ProbeResult {
  const value = JSON.parse(raw) as Record<string, unknown>;
  return {
    fileName: asString(value.fileName, 'download'),
    finalUrl: asString(value.finalUrl),
    totalBytes: asNumber(value.totalBytes),
    supportsRanges: asBoolean(value.supportsRanges),
    contentType: typeof value.contentType === 'string' ? value.contentType : null,
  };
}

let emitter: NativeEventEmitter | null = null;

function eventEmitter(): NativeEventEmitter {
  if (!emitter) {
    // The native module implements addListener/removeListeners, which is what
    // NativeEventEmitter requires on Android.
    emitter = new NativeEventEmitter(nativeModule);
  }
  return emitter;
}

export const pdmEngine: PDMEngine = {
  async initialize(): Promise<EngineInfo> {
    return parseInfo(await native().initialize());
  },

  async getDownloads(): Promise<DownloadTask[]> {
    return parseTasks(await native().getDownloads());
  },

  async addDownload(request: DownloadRequest): Promise<DownloadTask> {
    const raw = await native().addDownload(
      request.url.trim(),
      request.fileName?.trim() || null,
      request.connections ?? 8,
      request.speedLimitKbps ?? 0,
      request.startNow ?? true,
    );
    if (!raw) {
      throw new Error('The engine did not accept the download.');
    }
    return parseTask(JSON.parse(raw) as unknown);
  },

  async pauseDownload(id: string): Promise<void> {
    await native().pauseDownload(id);
  },

  async resumeDownload(id: string): Promise<void> {
    await native().resumeDownload(id);
  },

  async cancelDownload(id: string): Promise<void> {
    await native().cancelDownload(id);
  },

  async removeDownload(id: string): Promise<void> {
    await native().removeDownload(id);
  },

  async clearFinished(): Promise<void> {
    await native().clearFinished();
  },

  async probe(url: string): Promise<ProbeResult> {
    return parseProbe(await native().probeUrl(url.trim()));
  },

  async setSpeedLimit(kbps: number): Promise<void> {
    native().setSpeedLimit(kbps);
  },

  async getDefaultDirectory(): Promise<string> {
    return native().getDefaultDirectory();
  },

  subscribeToEvents(callback: (event: DownloadEvent) => void): () => void {
    let previous = new Map<string, DownloadTask>();
    return this.subscribeToTasks(tasks => {
      for (const task of tasks) {
        const before = previous.get(task.id);
        const progress = task.totalBytes > 0 ? task.downloadedBytes / task.totalBytes : 0;
        if (!before) {
          callback({ type: 'state_changed', task, progress });
        } else if (before.status !== task.status) {
          callback({
            type: task.status === 'completed' || task.status === 'failed' ? 'finished' : 'state_changed',
            task,
            progress,
          });
        } else if (before.downloadedBytes !== task.downloadedBytes) {
          callback({ type: 'progress', task, progress });
        }
      }
      previous = new Map(tasks.map(task => [task.id, task]));
    });
  },

  subscribeToTasks(callback: (tasks: DownloadTask[]) => void): () => void {
    if (!nativeModule) {
      return () => undefined;
    }
    nativeModule.addListener(TASKS_EVENT);
    const subscription = eventEmitter().addListener(TASKS_EVENT, (raw: string) => {
      try {
        callback(parseTasks(raw));
      } catch {
        // A malformed frame must not kill the subscription; the next engine
        // event carries the full list again.
      }
    });
    return () => subscription.remove();
  },
};

export const settingsBridge = {
  async get(key: string, fallback: string): Promise<string> {
    if (!nativeModule) {
      return fallback;
    }
    return native().getSetting(key, fallback);
  },
  async set(key: string, value: string): Promise<void> {
    if (!nativeModule) {
      return;
    }
    await native().setSetting(key, value);
  },
  setWifiOnly(enabled: boolean): void {
    nativeModule?.setWifiOnly(enabled);
  },
  async notificationsAllowed(): Promise<boolean> {
    if (!nativeModule) {
      return false;
    }
    return native().hasNotificationPermission();
  },
  requestNotifications(): void {
    nativeModule?.requestNotificationPermission();
  },
};

export { TASKS_EVENT };
