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
test("coalesces send echoes without fetching pending items", async () => {
  const { request, feed } = setup();
  const initial = Promise.withResolvers<unknown>();
  request.mockImplementation(async (url) =>
    url === path ? initial.promise : { messages: [row(2)], request_updates: [], sync_seq: 2 },
  );
  const first = feed.refresh();
  await Promise.resolve();
  const sent = { full: false, changedMessages: [], throughSeq: 2 };
  const second = feed.refresh(sent);
  const third = feed.refresh(sent);
  initial.resolve({ messages: [row(1)], sync_seq: 1 });
  await Promise.all([first, second, third]);
  await feed.refresh(sent);
  expect(request.mock.calls.map(([url]) => url)).toEqual([
    path,
    path + "?after_seq=1&after_sync_seq=1",
  ]);
});

test("opens the snapshot message page and fetches only newer messages on the first update", async () => {
  const { api, summary, request } = setup();
  const first = { sync_seq: 5, messages: [row(1)], request_updates: [] };
  const feed = createChannelFeed(
    { api, summary, deliver: vi.fn() },
    "studio",
    "general",
    new AbortController().signal,
    first as Awaited<ReturnType<CoworkApi["messages"]>>,
  );
  await feed.refresh();
  expect(feed.messages.map((m) => m.id)).toEqual(["m1"]);
  expect(request).not.toHaveBeenCalled();
  request.mockResolvedValue({ sync_seq: 6, messages: [row(2)], request_updates: [] });
  await feed.refresh({ full: false, throughSeq: 2, changedMessages: [] });
  expect(feed.messages.map((m) => m.id)).toEqual(["m1", "m2"]);
  expect(request.mock.calls.map(([url]) => url)).toEqual([path + "?after_seq=1&after_sync_seq=5"]);
});

test("summary invalidations during a load share a single follow-up", async () => {
  const { request, summary } = setup();
  const first = Promise.withResolvers<unknown>();
  request.mockReturnValueOnce(first.promise).mockResolvedValue({});
  const load = summary.refresh();
  await Promise.resolve();
  const updates = [summary.refresh(), summary.refresh()];
  expect(request).toHaveBeenCalledOnce();
  first.resolve({});
  await Promise.all([load, ...updates]);
  expect(request).toHaveBeenCalledTimes(2);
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
  request.mockResolvedValue({ channels: [], sync_seq: 0, team: { id: "studio" } });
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
  socket.onEvent({ type: "session.ready", sync_seq: 0, online_user_ids: [], preference: "online" });
  expect(request.mock.calls.filter(([url]) => url.includes("/snapshot"))).toHaveLength(1);
  expect(update).not.toHaveBeenCalled();
  request.mockClear();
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
  socket.onClose?.(new CloseEvent("close"));
  socket.onOpen?.();
  socket.onEvent({ type: "session.ready", sync_seq: 2, online_user_ids: [], preference: "online" });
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
test("loads over HTTP on a stalled socket and serializes later channel invalidations", async () => {
  vi.useFakeTimers();
  const { api, summary, request } = setup();
  let socket!: TeamWsHandlers;
  const session = createTeamSession(
    {
      api,
      summary,
      connectTeamWs(_id, handlers) {
        socket = handlers;
        return { close: vi.fn() };
      },
    },
    () => "general",
    vi.fn(),
  );
  request.mockResolvedValue({ channels: [], sync_seq: 2 });
  const stop = session.connect("studio");
  // The request starts in the same turn even if the socket takes seconds to open.
  expect(request.mock.calls.map(([url]) => url)).toEqual([
    "/teams/studio/snapshot?channel_id=general",
  ]);
  await vi.advanceTimersByTimeAsync(2000);
  socket.onOpen?.();
  socket.onEvent({ type: "session.ready", sync_seq: 2, online_user_ids: [], preference: "online" });
  await vi.advanceTimersByTimeAsync(0);
  expect(request).toHaveBeenCalledOnce();
  const inFlight = Promise.withResolvers<unknown>();
  request.mockClear().mockReturnValueOnce(inFlight.promise);
  for (const seq of [1, 2, 3]) {
    socket.onEvent({ type: "message.created", channel_id: "general", seq });
    await vi.advanceTimersByTimeAsync(50);
  }
  expect(request).toHaveBeenCalledTimes(1);
  inFlight.resolve({ channels: [] });
  await vi.advanceTimersByTimeAsync(0);
  expect(request.mock.calls.map(([url]) => url)).toEqual([
    "/teams/studio/channels",
    "/teams/studio/channels",
  ]);
  stop();
});

test("read acknowledgements update unread counts without reloading channels or the feed", async () => {
  vi.useFakeTimers();
  const { api, summary, request } = setup();
  request.mockResolvedValue({
    channels: [
      {
        id: "general",
        last_message_seq: 6,
        last_read_seq: 0,
        unread_count: 6,
        unread_mention_count: 2,
      },
    ],
  });
  let socket!: TeamWsHandlers;
  const session = createTeamSession(
    {
      api,
      summary,
      connectTeamWs(_id, handlers) {
        socket = handlers;
        return { close: vi.fn() };
      },
    },
    () => "general",
    vi.fn(),
  );
  const stop = session.connect("studio");
  socket.onOpen?.();
  await vi.advanceTimersByTimeAsync(0);
  const feed = vi.fn();
  session.subscribe("general", feed);
  request.mockClear();
  socket.onEvent({ type: "inbox.updated", request_id: "task" });
  for (const seq of [2, 4])
    socket.onEvent({
      type: "attention.updated",
      channel_id: "general",
      last_read_seq: seq,
      unread_mention_count: 1,
    });
  await vi.advanceTimersByTimeAsync(50);
  expect(session.snapshot?.channels[0]).toMatchObject({
    last_read_seq: 4,
    unread_count: 2,
    unread_mention_count: 1,
  });
  expect(feed).not.toHaveBeenCalled();
  expect(request.mock.calls.map(([url]) => url)).toEqual(["/inbox/summary"]);
  stop();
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

test.each([false, true])(
  "handshake reconciles its revision with a pending snapshot (missed write %s)",
  async (gap) => {
    vi.useFakeTimers();
    const { api, summary, request } = setup();
    const snapshot = Promise.withResolvers<unknown>();
    const data = { channels: [], sync_seq: 10 };
    request
      .mockReturnValueOnce(snapshot.promise)
      .mockResolvedValue({ ...data, sync_seq: 11, online_user_ids: ["me"] });
    let socket!: TeamWsHandlers;
    const session = createTeamSession(
      {
        api,
        summary,
        connectTeamWs(_, handlers) {
          socket = handlers;
          return { close: vi.fn() };
        },
      },
      () => undefined,
      vi.fn(),
    );
    const stop = session.connect("studio");
    expect(request.mock.calls.map(([path]) => path)).toEqual(["/teams/studio/snapshot"]);
    socket.onOpen?.();
    socket.onEvent({
      type: "session.ready",
      sync_seq: gap ? 11 : 9,
      online_user_ids: ["me"],
      preference: "online",
    });
    const feed = vi.fn();
    session.subscribe("general", feed);
    socket.onEvent({ type: "message.created", channel_id: "general", seq: 1, sync_seq: 10 });
    await vi.advanceTimersByTimeAsync(100);
    snapshot.resolve(data);
    await vi.advanceTimersByTimeAsync(0);
    expect(session.snapshot?.online_user_ids).toEqual(["me"]);
    expect(request.mock.calls.filter(([path]) => path.includes("/snapshot"))).toHaveLength(
      gap ? 2 : 1,
    );
    expect(feed).toHaveBeenCalledTimes(gap ? 1 : 0);
    stop();
  },
);
