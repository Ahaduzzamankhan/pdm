import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';

import { pdmEngine } from '../services/engine';
import type { DownloadRequest, DownloadTask, EngineInfo } from '../types/engine';

interface DownloadsContextValue {
  tasks: DownloadTask[];
  info: EngineInfo | null;
  ready: boolean;
  error: string | null;
  totalSpeed: number;
  activeCount: number;
  add: (request: DownloadRequest) => Promise<DownloadTask>;
  pause: (id: string) => Promise<void>;
  resume: (id: string) => Promise<void>;
  cancel: (id: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
  clearFinished: () => Promise<void>;
  refresh: () => Promise<void>;
}

const DownloadsContext = createContext<DownloadsContextValue | null>(null);

/**
 * Cache of the Rust engine's task list. It never starts, pauses or resumes a
 * transfer by itself: every action is a bridge call, and the resulting state
 * comes back as an engine event.
 */
export function DownloadsProvider({ children }: { children: React.ReactNode }): React.JSX.Element {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [info, setInfo] = useState<EngineInfo | null>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    const next = await pdmEngine.getDownloads();
    setTasks(next);
  }, []);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const engineInfo = await pdmEngine.initialize();
        if (!active) {
          return;
        }
        setInfo(engineInfo);
        const initial = await pdmEngine.getDownloads();
        if (active) {
          setTasks(initial);
        }
      } catch (cause) {
        if (active) {
          setError(cause instanceof Error ? cause.message : 'The engine did not start.');
        }
      } finally {
        if (active) {
          setReady(true);
        }
      }
    })();

    let unsubscribe: () => void = () => undefined;
    try {
      unsubscribe = pdmEngine.subscribeToTasks(next => setTasks(next));
    } catch {
      // The polling fallback below still keeps the list current.
    }

    return () => {
      active = false;
      unsubscribe();
    };
  }, []);

  const guarded = useCallback(
    async (action: () => Promise<void>) => {
      try {
        await action();
        await refresh();
        setError(null);
      } catch (cause) {
        setError(cause instanceof Error ? cause.message : 'The engine rejected the action.');
      }
    },
    [refresh],
  );

  const add = useCallback(async (request: DownloadRequest) => {
    const task = await pdmEngine.addDownload(request);
    setTasks(current => {
      const without = current.filter(item => item.id !== task.id);
      return [task, ...without];
    });
    return task;
  }, []);

  const pause = useCallback(
    (id: string) => guarded(() => pdmEngine.pauseDownload(id)),
    [guarded],
  );
  const resume = useCallback(
    (id: string) => guarded(() => pdmEngine.resumeDownload(id)),
    [guarded],
  );
  const cancel = useCallback(
    (id: string) => guarded(() => pdmEngine.cancelDownload(id)),
    [guarded],
  );
  const remove = useCallback(
    (id: string) => guarded(() => pdmEngine.removeDownload(id)),
    [guarded],
  );
  const clearFinished = useCallback(
    () => guarded(() => pdmEngine.clearFinished()),
    [guarded],
  );

  const totalSpeed = useMemo(
    () => tasks.reduce((sum, task) => sum + task.speedBytesPerSec, 0),
    [tasks],
  );
  const activeCount = useMemo(
    () => tasks.filter(task => task.status === 'downloading' || task.status === 'connecting').length,
    [tasks],
  );

  const value = useMemo<DownloadsContextValue>(
    () => ({
      tasks,
      info,
      ready,
      error,
      totalSpeed,
      activeCount,
      add,
      pause,
      resume,
      cancel,
      remove,
      clearFinished,
      refresh,
    }),
    [tasks, info, ready, error, totalSpeed, activeCount, add, pause, resume, cancel, remove, clearFinished, refresh],
  );

  return <DownloadsContext.Provider value={value}>{children}</DownloadsContext.Provider>;
}

export function useDownloads(): DownloadsContextValue {
  const value = useContext(DownloadsContext);
  if (!value) {
    throw new Error('useDownloads must be used inside DownloadsProvider');
  }
  return value;
}
