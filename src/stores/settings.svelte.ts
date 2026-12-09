import { api } from "../services/api";
import type { AppInfo, AppSettings, Category } from "../services/types";

const DEFAULTS: AppSettings = {
  downloadDirectory: "",
  maxConcurrent: 3,
  maxConnections: 8,
  maxTotalConnections: 24,
  globalSpeedLimit: null,
  theme: "system",
  startQueuedAutomatically: true,
};

class SettingsStore {
  value = $state<AppSettings>({ ...DEFAULTS });
  categories = $state<Category[]>([]);
  info = $state<AppInfo | null>(null);
  loaded = $state(false);

  async load() {
    const [settings, categories, info] = await Promise.all([
      api.getSettings(),
      api.listCategories(),
      api.appInfo(),
    ]);
    this.value = settings;
    this.categories = categories;
    this.info = info;
    this.loaded = true;
    return settings;
  }

  async save(next: AppSettings) {
    this.value = await api.saveSettings(next);
    return this.value;
  }
}

export const settings = new SettingsStore();
