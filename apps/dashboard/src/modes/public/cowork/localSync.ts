import { ApiError } from "../../../api/errors";
import type { HostDevice } from "../../../device/hostContext";
import type { PublicTeamBot, TeamSnapshot } from "../../../features/cowork/types";
import { openBotChatStream } from "../../../services/botChatStream";
import { cowork } from "./client";

export function watchTeamBots(teamId: string, userId: string, devices: HostDevice[]) {
  const controller = new AbortController();
  const { signal } = controller;
  const stops: (() => void)[] = [];

  async function start() {
    const snapshot = await cowork<TeamSnapshot>(`/teams/${teamId}/snapshot`, undefined, { signal });
    if (signal.aborted) return;
    const bindings = new Map(snapshot.bots.map((bot) => [bot.id, bot]));
    const defaultBot = snapshot.my_default_bot.bot;
    if (defaultBot) bindings.set(defaultBot.id, defaultBot);
    for (const bot of bindings.values()) {
      if (bot.owner_user_id !== userId || !bot.device_id || !bot.local_bot_id) continue;
      const device = devices.find((device) => device.id === bot.device_id);
      if (device && !device.coworkEnabled) continue;
      const stop = watchBot(teamId, device, bot.local_bot_id, bot, signal);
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

function watchBot(
  teamId: string,
  device: HostDevice | undefined,
  localId: string,
  bot: PublicTeamBot,
  signal: AbortSignal,
) {
  if (device?.state === "connecting" || device?.state === "sign_in_required") return;
  const runtime = device?.state === "online" ? device.runtime : null;
  let status = bot.work_status;
  async function updateStatus() {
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
    try {
      await updateStatus();
    } finally {
      running = false;
      if (pending && !signal.aborted) {
        pending = false;
        schedule();
      }
    }
  }
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => void refresh().catch(() => {}), 250);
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
