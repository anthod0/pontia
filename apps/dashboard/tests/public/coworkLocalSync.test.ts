import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { HostDevice } from "../../src/device/hostContext";
import type { InboxItem } from "../../src/features/cowork/types";
import { watchTeamBots } from "../../src/modes/public/cowork/localSync";
import { openBotChatStream } from "../../src/services/botChatStream";
import { cowork } from "../../src/modes/public/cowork/client";

vi.mock("../../src/services/botChatStream", () => ({ openBotChatStream: vi.fn() }));
vi.mock("../../src/modes/public/cowork/client", () => ({ cowork: vi.fn() }));

const binding = {
  id: "public",
  local_bot_id: "bot",
  device_id: "device",
  owner_user_id: "me",
  work_status: "offline",
};
const getBotMessages = vi.fn();
const getBotMessageContext = vi.fn();
const device = {
  id: "device",
  state: "online",
  runtime: { api: { getBotMessages, getBotMessageContext } },
} as unknown as HostDevice;
const item = {
  owner_user_id: "me",
  request_id: "request",
  local_bot_message_id: "anchor",
  target_device_id: "device",
  target_local_bot_id: "bot",
  local_reply_count: 0,
} as InboxItem;
const changes = () =>
  vi
    .mocked(cowork)
    .mock.calls.filter(([, body]) => body)
    .map(([path, body, options]) => [path, options?.method, body]);
const update = () => vi.mocked(openBotChatStream).mock.calls[0][2]({ type: "changed" });
const advance = () => vi.advanceTimersByTimeAsync(300);
function setup(status = "offline") {
  const bot = { ...binding, work_status: status };
  vi.mocked(cowork).mockImplementation(async (path) =>
    path.endsWith("/snapshot")
      ? {
          bots: [bot, { ...bot, id: "foreign", owner_user_id: "someone" }],
          my_default_bot: { bot },
        }
      : {},
  );
}
beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(openBotChatStream).mockReturnValue(() => {});
  getBotMessages.mockResolvedValue({ status: { kind: "idle" } });
  setup();
});
afterEach(() => vi.useRealTimers());

test("coalesces Bot updates and reports transitions without sending helper details", async () => {
  const stop = watchTeamBots("team", "me", [device], []);
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "working", title: "private task" } });
  update();
  update();
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "processing" } });
  update();
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "idle" } });
  update();
  await advance();
  expect(changes()).toEqual(
    ["idle", "processing", "idle"].map((work_status) => [
      "/teams/team/bots/public/status",
      "PUT",
      { work_status },
    ]),
  );
  expect(getBotMessages).toHaveBeenCalledTimes(4);
  stop();
});

test("a confirmed disconnect reports offline once and leaves local counts alone", async () => {
  setup("processing");
  const stop = watchTeamBots(
    "team",
    "me",
    [{ ...device, state: "offline", runtime: null }],
    [item],
  );
  await advance();
  expect(changes()).toEqual([
    ["/teams/team/bots/public/status", "PUT", { work_status: "offline" }],
  ]);
  expect(openBotChatStream).not.toHaveBeenCalled();
  expect(getBotMessageContext).not.toHaveBeenCalled();
  stop();
});

test("counts only successful related Bot replies after the delivered input and retries failed writes", async () => {
  setup("idle");
  const rows = [
    { id: "earlier", kind: "bot_reply", status: "normal" },
    { id: "anchor", kind: "user_input", status: "normal" },
    { id: "followup", kind: "user_input", status: "normal" },
    { id: "failed", kind: "bot_reply", status: "failed" },
    { id: "reply", kind: "bot_reply", status: "normal", content: "private" },
  ];
  getBotMessageContext.mockResolvedValue({ messages: rows, truncated: false });
  vi.mocked(cowork)
    .mockResolvedValueOnce({ bots: [], my_default_bot: { bot: null } })
    .mockRejectedValueOnce(new Error("temporarily offline"));
  const stop = watchTeamBots("team", "me", [device], [item]);
  await advance();
  update();
  await advance();
  update();
  await advance();
  expect(changes()).toEqual(
    Array(2).fill(["/teams/team/requests/request/reply-count", "PATCH", { local_reply_count: 1 }]),
  );
  expect(getBotMessageContext).toHaveBeenCalledWith("bot", "anchor", expect.any(AbortSignal));
  stop();
});

test("stopping a watcher discards stale device reads", async () => {
  let finish!: (page: object) => void;
  getBotMessages.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const stop = watchTeamBots("team", "me", [device], []);
  await advance();
  stop();
  finish({ status: { kind: "processing" } });
  await advance();
  expect(changes()).toEqual([]);
});

test("counts linked replies beyond a truncated context across local timeline pages", async () => {
  const input = { id: "anchor", kind: "user_input", status: "normal" };
  const replies = Array.from({ length: 51 }, (_, i) => ({
    id: String(i),
    kind: "bot_reply",
    status: "normal",
  }));
  const unrelated = { ...replies[0], id: "unrelated" };
  getBotMessageContext.mockImplementation(async (_bot, id) => {
    if (id === "anchor") return { messages: [input, ...replies.slice(0, 49)], truncated: true };
    if (id === "unrelated") return { messages: [unrelated], truncated: false };
    return { messages: [input, replies[Number(id)]], truncated: false };
  });
  getBotMessages.mockImplementation(async (_bot, locator) =>
    locator.before
      ? { entries: [input, ...replies.slice(0, 30)], next_before: null }
      : { entries: [...replies.slice(30), unrelated], next_before: "earlier" },
  );
  vi.mocked(cowork).mockResolvedValueOnce({ bots: [], my_default_bot: { bot: null } });
  const stop = watchTeamBots("team", "me", [device], [item]);
  await advance();
  expect(changes()).toEqual([
    ["/teams/team/requests/request/reply-count", "PATCH", { local_reply_count: 51 }],
  ]);
  stop();
});
