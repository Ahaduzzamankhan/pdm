// Single place where the frontend talks to Rust. Every call is typed; the mock
// backend only exists so the interface can be developed in a browser.

import { invoke } from "@tauri-apps/api/core";
import { mockBackend } from "./mock";
import type {
  AddDownloadRequest,
  AppInfo,
  AppSettings,
  Category,
  Download,
  Probe,
} from "./types";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

export const api = {
  async listDownloads(): Promise<Download[]> {
    if (!isTauri()) return mockBackend.listDownloads();
    return call<Download[]>("list_downloads");
  },

  async getDownload(id: string): Promise<Download | null> {
    if (!isTauri()) return mockBackend.getDownload(id);
    return call<Download | null>("get_download", { id });
  },

  async probeUrl(url: string): Promise<Probe> {
    if (!isTauri()) return mockBackend.probeUrl(url);
    return call<Probe>("probe_url", { url });
  },

  async addDownload(request: AddDownloadRequest): Promise<Download> {
    if (!isTauri()) return mockBackend.addDownload(request);
    return call<Download>("add_download", { request });
  },

  async startDownloads(ids: string[]): Promise<Download[]> {
    if (!isTauri()) {
      await mockBackend.startDownloads(ids);
      return api.listDownloads();
    }
    return call<Download[]>("start_downloads", { ids });
  },

  async pauseDownloads(ids: string[]): Promise<Download[]> {
    if (!isTauri()) {
      await mockBackend.pauseDownloads(ids);
      return api.listDownloads();
    }
    return call<Download[]>("pause_downloads", { ids });
  },

  async cancelDownloads(ids: string[]): Promise<Download[]> {
    if (!isTauri()) {
      await mockBackend.cancelDownloads(ids);
      return api.listDownloads();
    }
    return call<Download[]>("cancel_downloads", { ids });
  },

  async removeDownloads(ids: string[], deleteFiles: boolean): Promise<void> {
    if (!isTauri()) return mockBackend.removeDownloads(ids);
    return call<void>("remove_downloads", { ids, deleteFiles });
  },

  async openDownloadFolder(id: string): Promise<void> {
    if (!isTauri()) return mockBackend.openDownloadFolder();
    return call<void>("open_download_folder", { id });
  },

  async openDownloadFile(id: string): Promise<void> {
    if (!isTauri()) return mockBackend.openDownloadFile();
    return call<void>("open_download_file", { id });
  },

  async revealDirectory(path: string): Promise<void> {
    if (!isTauri()) return mockBackend.revealDirectory();
    return call<void>("reveal_directory", { path });
  },

  async pickDirectory(defaultPath?: string): Promise<string | null> {
    if (!isTauri()) return mockBackend.pickDirectory();
    return call<string | null>("pick_directory", { defaultPath: defaultPath ?? null });
  },

  async getSettings(): Promise<AppSettings> {
    if (!isTauri()) return mockBackend.getSettings();
    return call<AppSettings>("get_settings");
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    if (!isTauri()) return mockBackend.saveSettings(settings);
    return call<AppSettings>("save_settings", { settings });
  },

  async listCategories(): Promise<Category[]> {
    if (!isTauri()) return mockBackend.listCategories();
    return call<Category[]>("list_categories");
  },

  async appInfo(): Promise<AppInfo> {
    if (!isTauri()) return mockBackend.appInfo();
    return call<AppInfo>("app_info");
  },

  async windowMinimize(): Promise<void> {
    if (!isTauri()) return;
    return call<void>("window_minimize");
  },

  async windowToggleMaximize(): Promise<boolean> {
    if (!isTauri()) return false;
    return call<boolean>("window_toggle_maximize");
  },

  async windowIsMaximized(): Promise<boolean> {
    if (!isTauri()) return false;
    return call<boolean>("window_is_maximized");
  },

  async windowClose(): Promise<void> {
    if (!isTauri()) return;
    return call<void>("window_close");
  },
};
