import { afterEach, expect, test, vi } from "vitest";
import { CoworkApi } from "../../src/features/cowork/api";
import { createChannelFeed } from "../../src/features/cowork/channelFeed.svelte";
import { createTeamSession, inviteCode } from "../../src/features/cowork/teamSession.svelte";
import { createSummaryStore } from "../../src/features/cowork/summaryStore.svelte";
import type { TeamWsHandlers } from "../../src/features/cowork/types";

afterEach(() => vi.useRealTimers());
const path = "/teams/studio/channels/general/messages";
function row(seq: number) {
  return { seq, id: "m" + seq, requests: [] };
}
function rows(first: number, count: number) {
  return Array.from({ length: count }, (_, i) => row(first + i));
}
function setup() {
  const request = vi.fn();
  const api = new CoworkApi(request);
  const summary = createSummaryStore(api);
  const controller = new AbortController();
  const feed = createChannelFeed(
    { api, summary, deliver: vi.fn() },
    "studio",
    "general",
    controller.signal,
  );
  return { request, api, summary, feed };
}
test("syncs a burst across pages and updates a request in previously paged history", async () => {
  const { request, feed } = setup();
  const card = { source_message_id: "m1", request_id: "task", status: "pending" };
  const updated = { ...card, status: "delivered" };
  const pages = new Map<string, unknown>([
    [path, { sync_seq: 8, messages: rows(2, 50) }],
    [path + "?cursor=2", { messages: [{ ...row(1), requests: [card] }] }],
    [
      path + "?after_seq=51&after_sync_seq=8",
      { sync_seq: 12, messages: rows(52, 50), request_updates: [updated] },
    ],
    [
      path + "?after_seq=101&after_sync_seq=12",
      { sync_seq: 13, messages: [row(102)], request_updates: [] },
    ],
  ]);
  request.mockImplementation(async (url: string) => {
    if (url.startsWith("/inbox?")) return { items: [] };
    if (!pages.has(url)) throw Error(url);
    const batch = pages.get(url);
    pages.delete(url);
    return batch;
  });
  await feed.refresh();
  await feed.older();
  await feed.refresh();
  expect(feed.error).toBe("");
  expect(feed.messages.map((m) => m.seq)).toEqual(Array.from({ length: 102 }, (_, i) => i + 1));
  expect(feed.messages[0].requests).toEqual([updated]);
  expect(feed.hasOlder).toBe(false);
});
test("preserves a higher visible watermark while a read is pending", async () => {
  const { request, feed } = setup();
  const write = Promise.withResolvers<void>();
  request.mockResolvedValue({}).mockReturnValueOnce(write.promise);
  const first = feed.markRead(4, 0);
  await feed.markRead(8, 0);
  await feed.markRead(6, 0);
  write.resolve();
  await first;
  await feed.markRead(8, 0);
  expect(
    request.mock.calls.filter(([url]) => url.endsWith("/read")).map(([, body]) => body.seq),
  ).toEqual([4, 8]);
});
test("routes coalesced events to their channel and recalibrates after structure changes or reconnect", async () => {
  vi.useFakeTimers();
  const { api, summary, request } = setup();
  request.mockResolvedValue({ channels: [], team: { id: "studio" } });
  let socket!: TeamWsHandlers;
  const close = vi.fn();
  const session = createTeamSession(
    {
      api,
      summary,
      connectTeamWs(_id, handlers) {
        socket = handlers;
        return { close };
      },
    },
    () => "general",
    vi.fn(),
  );
  const stop = session.connect("studio");
  const update = vi.fn();
  session.subscribe("general", update);
  socket.onOpen?.();
  request.mockClear();
  update.mockClear();
  socket.onEvent({ type: "message.created", channel_id: "other" });
  await vi.advanceTimersByTimeAsync(50);
  expect(update).not.toHaveBeenCalled();
  socket.onEvent({ type: "message.created", channel_id: "general" });
  socket.onEvent({ type: "request.updated", channel_id: "general" });
  socket.onEvent({ type: "message.updated", channel_id: "general", message_id: "m1" });
  await vi.advanceTimersByTimeAsync(50);
  expect(update.mock.calls).toEqual([[{ full: false, changedMessages: ["m1"] }]]);
  const snapshots = () => request.mock.calls.filter(([url]) => url.includes("/snapshot"));
  expect(snapshots()).toHaveLength(0);
  socket.onEvent({ type: "member.joined" });
  await vi.advanceTimersByTimeAsync(50);
  socket.onOpen?.();
  expect(snapshots()).toHaveLength(2);
  expect(update.mock.calls.slice(1)).toEqual([
    [{ full: true, changedMessages: [] }],
    [{ full: true, changedMessages: [] }],
  ]);
  const topic = vi.fn();
  session.subscribe("topic", topic);
  socket.onEvent({
    type: "message.updated",
    channel_id: "topic",
    message_id: "reply",
    parent_channel_id: "general",
    parent_message_id: "opening",
  });
  await vi.advanceTimersByTimeAsync(50);
  expect(topic).toHaveBeenLastCalledWith({ full: false, changedMessages: ["reply"] });
  expect(update).toHaveBeenLastCalledWith({ full: false, changedMessages: ["opening"] });
  socket.onEvent({ type: "channel.updated" });
  stop();
  await vi.advanceTimersByTimeAsync(50);
  expect(snapshots()).toHaveLength(2);
  expect(close).toHaveBeenCalledOnce();
});
test("accepts the same invite code from a bare code, relative path or full link", () => {
  for (const value of [
    "a-b_3",
    " /teams/join/a-b_3/ ",
    "https://pontia.dev/teams/join/a-b_3?from=team#join",
  ])
    expect(inviteCode(value)).toBe("a-b_3");
  expect(() => inviteCode("https://pontia.dev/teams/a-b_3")).toThrow();
});
