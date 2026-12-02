import type { DashboardHost } from "../../../device/hostContext";
import type { InboxItem, RequestCard } from "../../../features/cowork/types";
import { cowork } from "./client";

import { receiptKey } from "../../../features/cowork/context";
import { readStored, writeStored } from "$lib/storage";

interface Verified {
  content: string;
  target_device_id: string;
  target_local_bot_id: string;
}

export async function deliver(host: DashboardHost, item: InboxItem, card: RequestCard) {
  const key = receiptKey(item.request_id);
  const path = `/teams/${item.team_id}/requests/${item.request_id}`;
  await navigator.locks.request(key, async () => {
    let saved = readStored(key, { required: true });
    if (!saved) {
      const device = () =>
        host.devices.find((d) => d.id === item.target_device_id && d.state === "online")?.runtime;
      if (!device()) throw new Error("设备离线，上线后再发给 Bot");
      const target = {
        target_team_bot_id: card.target_team_bot_id,
        expected_message_version: card.latest_message_version,
      };
      const verified = await cowork<Verified>(path + "/verify-delivery", target);
      const runtime = device();
      if (!runtime || verified.target_device_id !== item.target_device_id)
        throw new Error("设备已变更，请刷新后重试");
      const sent = await runtime.api.sendBotMessage(verified.target_local_bot_id, verified.content);
      if (sent.status === "failed") throw new Error("Bot 未能接收消息");
      saved = JSON.stringify({
        ...target,
        delivered_prompt_text: verified.content,
        local_bot_message_id: sent.id,
      });
      writeStored(key, saved, { required: true });
    }
    await cowork(path + "/receipt", JSON.parse(saved));
    writeStored(key, null);
  });
}
