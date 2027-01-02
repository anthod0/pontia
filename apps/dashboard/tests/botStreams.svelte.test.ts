import "./shallowRouting";
import { render, waitFor } from "@testing-library/svelte";
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Bot, BotMessagePage } from "../src/api/types";
import { createBotDirectory } from "../src/features/bots/botDirectory.svelte";
import BotChatPage from "../src/pages/BotChatPage.svelte";
import { openDeviceStream } from "../src/services/deviceStream";
import { testDevice as device } from "./deviceFixture";

vi.mock("../src/services/deviceStream", () => ({ openDeviceStream: vi.fn() }));
vi.mock("../src/device/hostContext", async (original) => ({
  ...(await original<typeof import("../src/device/hostContext")>()),
  useDashboardHost: () => ({ activeDevice: { state: "online" } }),
}));

const open = vi.mocked(openDeviceStream);
const bot: Bot = {
  bot_id: "a",
  name: "Bot",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  reasoning_effort: null,
};
const page: BotMessagePage = {
  bot,
  entries: [],
  next_before: null,
  file_link_session: null,
  open_todo_count: 0,
  main_open_todo_count: 0,
  notice_session_id: null,
  generation_notice: null,
  status: { kind: "idle" },
};
let stop: () => void;
beforeEach(() => {
  open.mockReset().mockImplementation(() => vi.fn());
  vi.spyOn(device.api, "listBots").mockResolvedValue([bot]);
  vi.spyOn(device.api, "getBotMessages").mockResolvedValue(page);
  vi.spyOn(device.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
  vi.spyOn(device.api, "listWorkflows").mockResolvedValue([]);
  vi.spyOn(device.api, "listAgentClients").mockResolvedValue([]);
  vi.spyOn(device.api, "listAgentProfiles").mockResolvedValue([]);
});
afterEach(() => {
  stop();
  vi.restoreAllMocks();
});

async function directory() {
  stop = $effect.root(() => {
    createBotDirectory(device, () => true);
  });
  flushSync();
  await waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  return open.mock.calls[0][2];
}

test("a late chat shares the directory stream and membership changes only touch affected Bots", async () => {
  const push = await directory();
  push('{"type":"reset"}');
  const chat = render(BotChatPage, { botId: "a" });
  await waitFor(() => expect(device.api.getBotMessages).toHaveBeenCalledTimes(2));
  expect(open).toHaveBeenCalledTimes(1);
  const second = { ...bot, bot_id: "b" };
  device.queryClient.setQueryData(["bots"], [second, bot]);
  await waitFor(() => expect(open).toHaveBeenCalledTimes(2));
  expect(open.mock.calls[1][1]).toContain("/bots/b/");
  const closeA = open.mock.results[0].value;
  const closeB = open.mock.results[1].value;
  device.queryClient.setQueryData(["bots"], [bot]);
  await waitFor(() => expect(closeB).toHaveBeenCalledOnce());
  expect(open).toHaveBeenCalledTimes(2);
  stop();
  expect(closeA).not.toHaveBeenCalled();
  chat.unmount();
  expect(closeA).toHaveBeenCalledOnce();
});

test("first reset reuses the pending summary and bursts during it leave one trailing snapshot", async () => {
  const pending = Promise.withResolvers<BotMessagePage>();
  const get = vi.mocked(device.api.getBotMessages).mockReturnValueOnce(pending.promise);
  const cancel = vi.spyOn(device.queryClient, "cancelQueries");
  const push = await directory();
  vi.useFakeTimers();
  push('{"type":"reset"}');
  await vi.advanceTimersByTimeAsync(100);
  expect(cancel).not.toHaveBeenCalled();
  expect(get).toHaveBeenCalledOnce();
  expect(get.mock.calls[0][2]?.aborted).toBe(false);
  for (const type of ["changed", "reset", "topic_changed", "changed"]) {
    push(JSON.stringify({ type, topic_id: "t" }));
    await vi.advanceTimersByTimeAsync(100);
  }
  expect(get).toHaveBeenCalledOnce();
  get.mockResolvedValue({ ...page, open_todo_count: 3 });
  pending.resolve(page);
  await vi.advanceTimersByTimeAsync(200);
  expect(get).toHaveBeenCalledTimes(2);
  expect(device.queryClient.getQueryData(["bot-summary", "a"])).toMatchObject({
    open_todo_count: 3,
  });
});

test("chat and directory coalesce overlapping topic, message and recovery refreshes", async () => {
  const push = await directory();
  const chat = render(BotChatPage, { botId: "a" });
  const topics = vi.mocked(device.api.listBotTopics);
  await waitFor(() => expect(topics).toHaveBeenCalledOnce());
  vi.useFakeTimers();
  push('{"type":"reset"}');
  await vi.advanceTimersByTimeAsync(100);
  expect(topics).toHaveBeenCalledOnce();
  const history = () =>
    vi.mocked(device.api.getBotMessages).mock.calls.filter(([, options]) => !options?.limit);
  expect(history()).toHaveLength(1);
  push('{"type":"changed"}');
  push(
    '{"type":"message","message":{"id":"m","kind":"bot_reply","status":"normal","content":"hello","created_at":"2026-01-01T00:00:00Z"}}',
  );
  push('{"type":"topic_changed","topic_id":"t"}');
  await vi.advanceTimersByTimeAsync(150);
  expect(topics).toHaveBeenCalledTimes(2);
  expect(history()).toHaveLength(2);
  open.mock.calls[0][3]();
  push('{"type":"reset"}');
  await vi.advanceTimersByTimeAsync(150);
  expect(topics).toHaveBeenCalledTimes(3);
  expect(history()).toHaveLength(3);
  device.connection.openEpoch.set(null);
  device.connection.openEpoch.set(2);
  const recovery = device.invalidation.invalidateQueriesAfterConnectionRecovery();
  await vi.advanceTimersByTimeAsync(150);
  await recovery;
  push('{"type":"reset"}');
  await vi.advanceTimersByTimeAsync(150);
  expect(topics).toHaveBeenCalledTimes(4);
  expect(history()).toHaveLength(4);
  chat.unmount();
});
