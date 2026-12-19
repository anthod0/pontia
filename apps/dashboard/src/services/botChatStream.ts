import type { DeviceRuntime } from "../device/runtime";
import type { BotMessage, BotTopicSummary } from "../api/types";
import { openDeviceStream } from "./deviceStream";

export type BotUpdate =
  | { type: "typing" | "changed" | "reset" }
  | { type: "topic_changed"; topic_id: string }
  | { type: "topic_activity"; topic_id: string; work_status: BotTopicSummary["work_status"] }
  | { type: "message"; message: BotMessage };

export function openBotChatStream(
  device: DeviceRuntime,
  id: string,
  onUpdate: (update: BotUpdate) => void,
  onDisconnect: () => void,
): () => void {
  return openDeviceStream(
    device,
    `/api/v1/bots/${encodeURIComponent(id)}/stream?timeline=true`,
    (data) => onUpdate(JSON.parse(data) as BotUpdate),
    onDisconnect,
  );
}
