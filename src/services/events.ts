// Engine and queue event subscriptions.

import { listen } from "@tauri-apps/api/event";
import { isTauri } from "./api";
import { subscribeMock } from "./mock";
import type { EngineEvent, QueueInfo } from "./types";

export const ENGINE_EVENT = "pdm-engine";
export const QUEUE_EVENT = "pdm-queue";

export interface EventHandlers {
  onEngine: (event: EngineEvent) => void;
  onQueue: (info: QueueInfo) => void;
}

/// Connects to the backend event stream and returns an unsubscribe function.
export async function connectEvents(handlers: EventHandlers): Promise<() => void> {
  if (!isTauri()) {
    return subscribeMock(handlers.onEngine, handlers.onQueue);
  }

  const unlistenEngine = await listen<EngineEvent>(ENGINE_EVENT, (event) => {
    handlers.onEngine(event.payload);
  });
  const unlistenQueue = await listen<QueueInfo>(QUEUE_EVENT, (event) => {
    handlers.onQueue(event.payload);
  });

  return () => {
    unlistenEngine();
    unlistenQueue();
  };
}
