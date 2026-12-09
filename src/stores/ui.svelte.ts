import type { ThemePreference } from "../services/types";

export type ToastTone = "info" | "error" | "success";

export interface Toast {
  id: number;
  message: string;
  tone: ToastTone;
}

class UiStore {
  preference = $state<ThemePreference>("system");
  resolved = $state<"light" | "dark">("dark");
  detailsVisible = $state(true);
  newDownloadOpen = $state(false);
  settingsOpen = $state(false);
  toasts = $state<Toast[]>([]);

  #counter = 0;
  #media: MediaQueryList | null = null;
  #bound = false;

  init(preference: ThemePreference) {
    this.preference = preference;
    if (!this.#bound && typeof window !== "undefined") {
      this.#media = window.matchMedia("(prefers-color-scheme: dark)");
      this.#media.addEventListener("change", () => {
        if (this.preference === "system") this.#apply();
      });
      this.#bound = true;
    }
    this.#apply();
  }

  setPreference(preference: ThemePreference) {
    this.preference = preference;
    this.#apply();
  }

  #apply() {
    const prefersDark = this.#media?.matches ?? true;
    this.resolved =
      this.preference === "system" ? (prefersDark ? "dark" : "light") : this.preference;
    if (typeof document !== "undefined") {
      document.documentElement.dataset.theme = this.resolved;
    }
  }

  notify(message: string, tone: ToastTone = "info") {
    const id = ++this.#counter;
    this.toasts.push({ id, message, tone });
    setTimeout(() => this.dismiss(id), tone === "error" ? 6500 : 3800);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((toast) => toast.id !== id);
  }

  openNewDownload() {
    this.newDownloadOpen = true;
  }

  closeNewDownload() {
    this.newDownloadOpen = false;
  }

  openSettings() {
    this.settingsOpen = true;
  }

  closeSettings() {
    this.settingsOpen = false;
  }
}

export const ui = new UiStore();
