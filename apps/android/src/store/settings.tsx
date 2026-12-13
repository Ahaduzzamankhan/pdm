import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';

import { settingsBridge } from '../services/engine';

export interface AppSettings {
  /** Parallel connections the engine may open per download. */
  connectionsPerDownload: number;
  /** KiB/s; 0 means no limit. */
  speedLimitKbps: number;
  /** Simultaneous downloads the queue may run. */
  maxConcurrent: number;
  wifiOnly: boolean;
  autoStart: boolean;
  clipboardDetection: boolean;
  notifications: boolean;
  completionNotifications: boolean;
  defaultDirectory: string;
}

const DEFAULTS: AppSettings = {
  connectionsPerDownload: 8,
  speedLimitKbps: 0,
  maxConcurrent: 3,
  wifiOnly: false,
  autoStart: true,
  clipboardDetection: true,
  notifications: true,
  completionNotifications: true,
  defaultDirectory: '',
};

const STORAGE_KEY = 'app_settings';

interface SettingsContextValue {
  settings: AppSettings;
  loaded: boolean;
  defaultDirectory: string;
  update: <K extends keyof AppSettings>(key: K, value: AppSettings[K]) => void;
  reset: () => void;
}

const SettingsContext = createContext<SettingsContextValue | null>(null);

function clampInt(value: unknown, min: number, max: number, fallback: number): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return fallback;
  }
  return Math.min(max, Math.max(min, Math.round(value)));
}

function parse(raw: string): AppSettings {
  try {
    const value = JSON.parse(raw) as Partial<AppSettings>;
    return {
      connectionsPerDownload: clampInt(value.connectionsPerDownload, 1, 32, DEFAULTS.connectionsPerDownload),
      speedLimitKbps: clampInt(value.speedLimitKbps, 0, 1_000_000, DEFAULTS.speedLimitKbps),
      maxConcurrent: clampInt(value.maxConcurrent, 1, 16, DEFAULTS.maxConcurrent),
      wifiOnly: value.wifiOnly === true,
      autoStart: value.autoStart !== false,
      clipboardDetection: value.clipboardDetection !== false,
      notifications: value.notifications !== false,
      completionNotifications: value.completionNotifications !== false,
      defaultDirectory: typeof value.defaultDirectory === 'string' ? value.defaultDirectory : '',
    };
  } catch {
    return { ...DEFAULTS };
  }
}

export function SettingsProvider({ children }: { children: React.ReactNode }): React.JSX.Element {
  const [settings, setSettings] = useState<AppSettings>(DEFAULTS);
  const [loaded, setLoaded] = useState(false);
  const [defaultDirectory, setDefaultDirectory] = useState('');

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const [raw, directory] = await Promise.all([
          settingsBridge.get(STORAGE_KEY, ''),
          settingsBridge.get('download_directory', ''),
        ]);
        if (!active) {
          return;
        }
        const next = raw ? parse(raw) : { ...DEFAULTS };
        next.defaultDirectory = directory || next.defaultDirectory;
        setSettings(next);
        setDefaultDirectory(directory || next.defaultDirectory);
        // Push the saved policy into the engine on every start.
        if (next.speedLimitKbps > 0) {
          await settingsBridge.set('speed_limit_kbps', String(next.speedLimitKbps));
        }
        settingsBridge.setWifiOnly(next.wifiOnly);
      } catch {
        // Defaults are safe.
      } finally {
        if (active) {
          setLoaded(true);
        }
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  const persist = useCallback((next: AppSettings) => {
    setSettings(next);
    void settingsBridge.set(STORAGE_KEY, JSON.stringify(next)).catch(() => undefined);
  }, []);

  const update = useCallback(
    <K extends keyof AppSettings,>(key: K, value: AppSettings[K]) => {
      setSettings(current => {
        const next = { ...current, [key]: value };
        void settingsBridge.set(STORAGE_KEY, JSON.stringify(next)).catch(() => undefined);
        return next;
      });
    },
    [],
  );

  const reset = useCallback(() => persist({ ...DEFAULTS, defaultDirectory }), [persist, defaultDirectory]);

  const value = useMemo<SettingsContextValue>(
    () => ({ settings, loaded, defaultDirectory, update, reset }),
    [settings, loaded, defaultDirectory, update, reset],
  );

  return <SettingsContext.Provider value={value}>{children}</SettingsContext.Provider>;
}

export function useSettings(): SettingsContextValue {
  const value = useContext(SettingsContext);
  if (!value) {
    throw new Error('useSettings must be used inside SettingsProvider');
  }
  return value;
}
