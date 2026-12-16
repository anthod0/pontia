import { CoworkApi } from "../../../features/cowork/api";
import type { DashboardHost } from "../../../device/hostContext";
import type { InboxItem, RequestCard, SelfTriggerRequest } from "../../../features/cowork/types";
import { cowork } from "./client";

import { deliverAttachment } from "./deliveryAttachment";
import { CoworkError, receiptKey } from "../../../features/cowork/context";
import { readStored, scopedKey, writeStored } from "$lib/storage";

const api = new CoworkApi(cowork);

export async function deliver(host: DashboardHost, item: InboxItem, card: RequestCard) {
  return deliverRequest(host, item.team_id, {
    request_id: item.request_id,
    target_device_id: item.target_device_id,
    target_team_bot_id: item.target_team_bot_id ?? card.target_team_bot_id,
    latest_message_version: card.latest_message_version,
  });
}

class DeviceOffline extends Error {}

async function deliverRequest(
  host: DashboardHost,
  teamId: string,
  request: Omit<SelfTriggerRequest, "target_local_bot_id">,
): Promise<string> {
  const key = receiptKey(request.request_id);

  return navigator.locks.request(key, async () => {
    function targetDevice() {
      const target = host.devices.find((d) => d.id === request.target_device_id);
      if (target?.coworkEnabled === false || (target?.state === "online" && !target.coworkEnabled))
        throw new Error("Team is unavailable on this device.");
      return target;
    }
    let saved = readStored(key, { required: true });
    if (!saved) {
      function onlineRuntime() {
        const device = targetDevice();
        if (device?.state !== "online" || !device.runtime)
          throw new DeviceOffline("The device is offline. Send to the bot when it is back online.");
        return device.runtime;
      }
      onlineRuntime();
      const target = {
        target_team_bot_id: request.target_team_bot_id,
        expected_message_version: request.latest_message_version,
      };
      const verified = await api.verify(teamId, request.request_id, target);
      if (verified.target_device_id !== request.target_device_id)
        throw new Error("The device has changed. Refresh and try again.");
      const files = [];
      const storageKeys = [];
      for (const attachment of verified.attachments) {
        const storageKey = scopedKey("pontia.coworkUpload", request.request_id, attachment.id);
        files.push(await deliverAttachment(onlineRuntime(), teamId, attachment, storageKey));
        storageKeys.push(storageKey);
      }
      const cowork = {
        request_id: verified.request_id,
        team_name: verified.team_name,
        channel_kind: verified.channel_kind,
        channel_name: verified.channel_name,
        sender_name: verified.sender_name,
        body: verified.body,
        owner_instruction: verified.owner_instruction,
      };
      const sent = await onlineRuntime().api.sendBotMessage(verified.target_local_bot_id, {
        cowork,
        files,
      });
      if (sent.status === "failed") throw new Error("The bot could not receive the message.");
      saved = JSON.stringify({
        ...target,
        owner_instruction: verified.owner_instruction,
        local_bot_message_id: sent.id,
      });
      writeStored(key, saved, { required: true });
      for (const storageKey of storageKeys) writeStored(storageKey, null);
    }
    const receipt = JSON.parse(saved);
    targetDevice();
    try {
      await api.receipt(teamId, request.request_id, receipt);
    } catch (error) {
      if (error instanceof CoworkError && [400, 403, 404, 409, 410].includes(error.status))
        writeStored(key, null);
      throw error;
    }
    writeStored(key, null);
    return receipt.local_bot_message_id;
  });
}

export async function deliverSelfTrigger(
  host: DashboardHost,
  teamId: string,
  request: SelfTriggerRequest,
) {
  try {
    const localMessageId = await deliverRequest(host, teamId, request);
    return { delivered: true, localMessageId } as const;
  } catch (error) {
    return {
      delivered: false,
      reason: error instanceof DeviceOffline ? "offline" : "error",
    } as const;
  }
}
