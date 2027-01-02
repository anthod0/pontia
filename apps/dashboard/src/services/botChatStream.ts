import type { DeviceRuntime } from "../device/runtime";
import type { BotMessage, BotTopicSummary } from "../api/types";
import { openDeviceStream } from "./deviceStream";

export type BotUpdate =
  | { type: "typing" | "changed" | "reset" }
  | { type: "topic_changed"; topic_id: string }
  | { type: "topic_activity"; topic_id: string; work_status: BotTopicSummary["work_status"] }
  | { type: "message"; message: BotMessage };

interface Subscriber {
  onUpdate: (update: BotUpdate) => void;
  onDisconnect: () => void;
}

interface Stream {
  subscribers: Set<Subscriber>;
  close: () => void;
}

const streams = new WeakMap<DeviceRuntime, Map<string, Stream>>();

export function openBotChatStream(
  device: DeviceRuntime,
  id: string,
  onUpdate: (update: BotUpdate) => void,
  onDisconnect: () => void,
): () => void {
  let bots = streams.get(device);
  if (!bots) streams.set(device, (bots = new Map()));
  let stream = bots.get(id);
  if (!stream) {
    const subscribers = new Set<Subscriber>();
    // Mount and dashboard recovery already load snapshots. A retry of
    // just this stream has no corresponding dashboard refresh.
    let initial = true;
    const unsubscribe = device.connection.openEpoch.subscribe(() => {
      initial = true;
    });
    const stop = openDeviceStream(
      device,
      `/api/v1/bots/${encodeURIComponent(id)}/stream?timeline=true`,
      (data) => {
        const update = JSON.parse(data) as BotUpdate;
        const skip = initial && update.type === "reset";
        initial = false;
        if (!skip) for (const listener of subscribers) listener.onUpdate(update);
      },
      () => {
        initial = false;
        for (const listener of subscribers) listener.onDisconnect();
      },
    );
    stream = {
      subscribers,
      close() {
        unsubscribe();
        stop();
      },
    };
    bots.set(id, stream);
  }
  const subscriber = { onUpdate, onDisconnect };
  stream.subscribers.add(subscriber);
  return () => {
    if (!stream.subscribers.delete(subscriber) || stream.subscribers.size) return;
    bots.delete(id);
    stream.close();
  };
}
