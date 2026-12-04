import { ApiError } from "../../../api/errors";
import type { HostDevice } from "../../../device/hostContext";
import type { InboxItem, PublicTeamBot, TeamSnapshot } from "../../../features/cowork/types";
import { openBotChatStream } from "../../../services/botChatStream";
import { cowork } from "./client";
import { localReplyCount } from "./replyCount";
import { syncReplyCount } from "./deliveryBridge";

interface Target {
  device?: HostDevice;
  localId: string;
  bot?: PublicTeamBot;
  requests: InboxItem[];
}

export function watchTeamBots(
  teamId: string,
  userId: string,
  devices: HostDevice[],
  items: InboxItem[],
) {
  const controller = new AbortController();
  const { signal } = controller;
  const stops: (() => void)[] = [];

  async function start() {
    const snapshot = await cowork<TeamSnapshot>(`/teams/${teamId}/snapshot`, undefined, { signal });
    if (signal.aborted) return;
    const bindings = new Map(snapshot.bots.map((bot) => [bot.id, bot]));
    const defaultBot = snapshot.my_default_bot.bot;
    if (defaultBot) bindings.set(defaultBot.id, defaultBot);
    // A delivered request can outlive its team binding.
    const targets = new Map<string, Target>();
    function target(deviceId: string, localId: string) {
      const key = JSON.stringify([deviceId, localId]);
      let entry = targets.get(key);
      if (!entry) {
        entry = { device: devices.find((d) => d.id === deviceId), localId, requests: [] };
        targets.set(key, entry);
      }
      return entry;
    }
    for (const bot of bindings.values()) {
      if (bot.owner_user_id === userId && bot.device_id && bot.local_bot_id)
        target(bot.device_id, bot.local_bot_id).bot = bot;
    }
    for (const item of items) {
      if (item.owner_user_id === userId && item.local_bot_message_id)
        target(item.target_device_id, item.target_local_bot_id).requests.push(item);
    }

    for (const entry of targets.values()) {
      const stop = watchBot(teamId, entry, signal);
      if (stop) stops.push(stop);
    }
  }
  // Membership and connectivity are rediscovered on each account summary refresh.
  void start().catch(() => {});
  return () => {
    controller.abort();
    stops.forEach((stop) => stop());
  };
}

function watchBot(teamId: string, { device, localId, bot, requests }: Target, signal: AbortSignal) {
  if (device?.state === "connecting" || device?.state === "sign_in_required") return;
  const runtime = device?.state === "online" ? device.runtime : null;
  let status = bot?.work_status;
  const counts = new Map(requests.map((item) => [item.request_id, item.local_reply_count ?? 0]));
  async function updateStatus() {
    if (!bot) return;
    let next: PublicTeamBot["work_status"] = "offline";
    if (runtime) {
      try {
        const page = await runtime.api.getBotMessages(localId, { limit: 1 }, signal);
        next = page.status.kind === "idle" ? "idle" : "processing";
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 404)) throw error;
      }
    }
    if (status === next || signal.aborted) return;
    await cowork(
      `/teams/${teamId}/bots/${bot.id}/status`,
      { work_status: next },
      { method: "PUT", signal },
    );
    status = next;
  }
  async function updateCount(item: InboxItem) {
    if (!runtime) return;
    const anchor = item.local_bot_message_id!;
    const count = await localReplyCount(runtime.api, localId, anchor, signal);
    if (count === undefined || count === counts.get(item.request_id) || signal.aborted) return;
    await syncReplyCount(teamId, item.request_id, count, signal);
    counts.set(item.request_id, count);
  }
  let timer: ReturnType<typeof setTimeout>;
  let running = false;
  let pending = false;
  async function refresh() {
    if (signal.aborted) return;
    if (running) {
      pending = true;
      return;
    }
    running = true;
    // Each endpoint retries independently on the next event or summary refresh.
    await Promise.allSettled([updateStatus(), ...requests.map(updateCount)]);
    running = false;
    if (pending && !signal.aborted) {
      pending = false;
      schedule();
    }
  }
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => void refresh(), 250);
  }
  schedule();
  const close =
    runtime &&
    openBotChatStream(
      runtime,
      localId,
      (event) => {
        if (event.type !== "typing") schedule();
      },
      schedule,
    );
  return () => {
    clearTimeout(timer);
    close?.();
  };
}
