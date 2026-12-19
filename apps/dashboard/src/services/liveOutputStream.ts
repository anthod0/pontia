import type { LiveOutputEvent } from "../lib/session-chat/liveOutput";

import type { DeviceRuntime } from "../device/runtime";
import { openDeviceStream } from "./deviceStream";

export interface LiveOutputStreamHandlers {
  onEvent: (event: LiveOutputEvent) => void;
  onDisconnected: () => void;
}
export function createLiveOutput(device: DeviceRuntime) {
  function openLiveOutputStream(sessionId: string, handlers: LiveOutputStreamHandlers): () => void {
    return openDeviceStream(
      device,
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/live-output/stream`,
      (data) => handleFrame(data, handlers.onEvent),
      handlers.onDisconnected,
    );
  }

  function handleFrame(data: string, onEvent: (event: LiveOutputEvent) => void): void {
    try {
      const event = JSON.parse(data) as LiveOutputEvent;
      if (event.type === "snapshot" || event.type === "updates" || event.type === "closed")
        onEvent(event);
    } catch {
      // A reconnecting snapshot will recover from malformed or truncated frames.
    }
  }
  return { openLiveOutputStream };
}
