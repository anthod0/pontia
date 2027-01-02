import { get } from "svelte/store";
import { afterEach, expect, test, vi } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { BotTimeline, compareBotEntries } from "../src/lib/botTimeline.svelte";
import type { BotEntry, BotMessage, BotMessagePage } from "../src/api/types";
import { ApiError } from "../src/api/errors";
import { testDevice } from "./deviceFixture";

function message(n: number): BotMessage {
  return {
    id: String(n),
    kind: "user_input",
    content: String(n),
    status: "normal",
    created_at: new Date(n).toISOString(),
  };
}

function page(entries: BotEntry[], before: string | null, session = "s"): BotMessagePage {
  return {
    bot: {
      bot_id: "bot",
      name: "Bot",
      description: null,
      avatar_shape: "classic",
      avatar_color: "blue",
      client_type: "pi",
      client_key: "default",
      model: "test",
      reasoning_effort: null,
    },
    status: { kind: "idle" },
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: session,
    generation_notice: null,
    next_before: before,
    entries,
  };
}

afterEach(() => vi.restoreAllMocks());

test("only suppresses transient refresh failures while disconnected", async () => {
  const status = testDevice.connection.sseStatus;
  const previous = get(status);
  vi.spyOn(testDevice.api, "getBotMessages").mockRejectedValue(new TypeError("Failed to fetch"));
  const timeline = new BotTimeline(testDevice, "connection");
  try {
    status.set("open");
    timeline.refresh();
    await waitFor(() => expect(timeline.refreshError).toBe("Failed to fetch"));
    status.set("reconnecting");
    timeline.refresh();
    await waitFor(() => expect(timeline.refreshError).toBe(""));
  } finally {
    timeline.destroy();
    status.set(previous);
  }
});

test("updates the bookmark on an existing message received from another Dashboard", async () => {
  const entry = message(1);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(page([entry], null));
  const timeline = new BotTimeline(testDevice, "bookmarks");
  try {
    timeline.refresh(true);
    await waitFor(() => expect(timeline.entries).toHaveLength(1));
    for (const bookmarked_at of ["2026-12-09T09:00:00Z", null]) {
      timeline.message({ ...entry, bookmarked_at });
      expect(timeline.entries).toEqual([{ ...entry, bookmarked_at }]);
    }
  } finally {
    timeline.destroy();
  }
});

test("loads overlapping history once and catches up across a missed tail while reconciling an older visible row", async () => {
  let total = 150;
  let failed = false;
  const fetch = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockImplementation(async (_id, { before, around }) => {
      const end = before ? Number(before) : around ? Number(around) + 26 : total;
      const start = Math.max(0, end - 50);
      const entries = Array.from({ length: end - start }, (_, i) => message(start + i));
      const edited = entries.find((row) => row.id === "80");
      if (edited && failed) edited.status = "failed";
      return page(entries, start ? String(start) : null);
    });
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh(true);
  await waitFor(() => expect(timeline.entries).toHaveLength(50));
  timeline.loadOlder();
  timeline.loadOlder();
  await waitFor(() => expect(timeline.entries).toHaveLength(100));
  timeline.setVisible(["80"]);
  total = 276;
  failed = true;
  timeline.refresh(true);
  await waitFor(() =>
    expect(timeline.entries.find((row) => row.id === "80")).toMatchObject({ status: "failed" }),
  );
  expect(timeline.entries.map((row) => row.id)).toEqual(
    Array.from({ length: 226 }, (_, i) => String(i + 50)),
  );
  expect(fetch.mock.calls.filter(([, p]) => p.before === "100")).toHaveLength(1);
  timeline.message(message(80));
  expect(timeline.entries.find((row) => row.id === "80")).toMatchObject({ status: "normal" });
  timeline.destroy();
});

test("retries a failed history page at its original cursor, and refreshes a rotated generation", async () => {
  const notice = {
    id: "notice",
    session_id: "s",
    turn_id: null,
    failure: { category: "network" as const, summary: "Connection lost", retryable: true },
    kind: "session.exited" as const,
    created_at: message(3).created_at,
  };
  const fetch = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockResolvedValueOnce(page([message(2), notice], "old"))
    .mockRejectedValueOnce(new Error("offline"))
    .mockRejectedValueOnce(new ApiError("rotated", "bot_timeline_reset", 409))
    .mockResolvedValueOnce(page([message(2), message(4)], "new", "s2"))
    .mockResolvedValueOnce(page([message(1), message(2)], null, "s2"));
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toHaveLength(2));
  timeline.loadOlder();
  await waitFor(() => expect(timeline.historyError).toBeTruthy());
  expect(timeline.before).toBe("old");
  expect(timeline.entries[1]).toEqual(notice);
  timeline.loadOlder();
  await waitFor(() => expect(timeline.entries.map((e) => e.id)).toEqual(["1", "2", "notice", "4"]));
  expect(timeline.before).toBeNull();
  expect(fetch.mock.calls.filter(([, p]) => p.before === "old")).toHaveLength(2);
  timeline.destroy();
});

test("a transport cancellation leaves the timeline available for the next refresh", async () => {
  const next = Promise.withResolvers<BotMessagePage>();
  const read = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockRejectedValueOnce(new DOMException("signal is aborted without reason", "AbortError"))
    .mockReturnValueOnce(next.promise);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  timeline.refresh();
  await waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  expect(timeline.refreshError).toBe("");
  next.resolve(page([message(1)], null));
  await waitFor(() => expect(timeline.entries).toEqual([message(1)]));
  timeline.destroy();
});

test("a newer stream update wins over an in-flight page; switching Bot ignores a late response", async () => {
  const fetch = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockResolvedValueOnce(page([message(4)], null));
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toHaveLength(1));
  let finish!: (page: BotMessagePage) => void;
  fetch.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  timeline.refresh();
  timeline.message({ ...message(4), status: "failed" });
  finish(page([message(4)], null));
  await waitFor(() => expect(fetch).toHaveBeenCalledTimes(3));
  expect(timeline.entries[0]).toMatchObject({ status: "failed" });
  timeline.destroy();
  finish(page([message(6)], null));
  await Promise.resolve();
  expect(timeline.entries.map((e) => e.id)).toEqual(["4"]);
});

test("keeps an accepted input pending until a refresh confirms its message id", async () => {
  const confirmation = Promise.withResolvers<BotMessagePage>();
  vi.spyOn(testDevice.api, "getBotMessages")
    .mockResolvedValueOnce(page([], null))
    .mockReturnValueOnce(confirmation.promise);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.bot).not.toBeNull());
  const accepted = message(1);

  timeline.optimisticMessage(accepted);

  expect(timeline.entries).toEqual([accepted]);
  expect(timeline.isPending(accepted.id)).toBe(true);
  confirmation.resolve(page([accepted], null));
  await waitFor(() => expect(timeline.isPending(accepted.id)).toBe(false));
  expect(timeline.entries).toEqual([accepted]);
  timeline.destroy();
});

test("replaces an optimistic input with an SSE message by content without duplicating it", async () => {
  const refresh = Promise.withResolvers<BotMessagePage>();
  vi.spyOn(testDevice.api, "getBotMessages")
    .mockResolvedValueOnce(page([], null))
    .mockReturnValueOnce(refresh.promise);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.bot).not.toBeNull());
  const accepted = message(2);
  timeline.optimisticMessage(accepted);
  const streamed = { ...accepted, id: "server-2" };

  timeline.message(streamed);

  expect(timeline.entries).toEqual([streamed]);
  expect(timeline.isPending(accepted.id)).toBe(false);
  expect(timeline.entries).toHaveLength(1);
  refresh.resolve(page([streamed], null));
  await waitFor(() => expect(timeline.entries).toEqual([streamed]));
  timeline.destroy();
});

test("orders mixed timestamps by UTC millisecond and binary ID", () => {
  const a = { ...message(1), id: "Z", created_at: "2026-11-20T10:00:00.123999+08:00" };
  const b = { ...message(2), id: "a", created_at: "2026-11-20T02:00:00.123Z" };
  expect([b, a].sort(compareBotEntries).map((row) => row.id)).toEqual(["Z", "a"]);
});

test("keeps workflow entries when the Bot generation rotates", async () => {
  const workflow = {
    id: "wf_build",
    kind: "workflow" as const,
    workflow_id: "wf_build",
    title: "Build release",
    created_at: message(1).created_at,
  };
  vi.spyOn(testDevice.api, "getBotMessages")
    .mockResolvedValueOnce(page([workflow], "older", "s1"))
    .mockResolvedValueOnce(page([message(2)], null, "s2"));
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toEqual([workflow]));

  timeline.refresh();

  await waitFor(() => expect(timeline.entries.map((row) => row.id)).toEqual(["wf_build", "2"]));
  timeline.destroy();
});

test("refreshes the chat and shared sidebar summary through processing, working, busy, and idle", async () => {
  const fetch = vi.spyOn(testDevice.api, "getBotMessages");
  const timeline = new BotTimeline(testDevice, "bot");
  const statuses: BotMessagePage["status"][] = [
    { kind: "processing" },
    { kind: "working", title: "Review changes" },
    { kind: "busy" },
    { kind: "idle" },
  ];
  for (const status of statuses) {
    fetch.mockResolvedValue({
      ...page([], null),
      status,
      open_todo_count: 3,
      main_open_todo_count: 3,
    });
    timeline.refresh();
    await waitFor(() => expect(timeline.status).toEqual(status));
    expect(testDevice.queryClient.getQueryData(["bot-summary", "bot"])).toEqual({
      file_link_session: null,
      status,
      open_todo_count: 3,
      main_open_todo_count: 3,
    });
  }
  timeline.destroy();
});

function history(total: number) {
  return vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockImplementation(async (_id, { before, around }) => {
      if (around !== undefined) {
        if (Number(around) >= total)
          throw new ApiError("Bot timeline entry not found", "not_found", 404);
        return page([message(Number(around))], null);
      }
      const end = before ? Number(before) : total;
      const start = Math.max(0, end - 50);
      return page(
        Array.from({ length: end - start }, (_, i) => message(start + i)),
        start ? String(start) : null,
      );
    });
}

test("reveals an old entry by loading every page back to it", async () => {
  history(300);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toHaveLength(50));
  await expect(timeline.reveal("120")).resolves.toBe(true);
  expect(timeline.entries.map((row) => row.id)).toEqual(
    Array.from({ length: 200 }, (_, i) => String(i + 100)),
  );
  timeline.destroy();
});

test("reveals a loaded entry without fetching", async () => {
  const fetch = history(300);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toHaveLength(50));
  const calls = fetch.mock.calls.length;
  await expect(timeline.reveal("280")).resolves.toBe(true);
  expect(fetch).toHaveBeenCalledTimes(calls);
  timeline.destroy();
});

test("reports an entry that does not exist without loading older history", async () => {
  history(300);
  const timeline = new BotTimeline(testDevice, "bot");
  timeline.refresh();
  await waitFor(() => expect(timeline.entries).toHaveLength(50));
  await expect(timeline.reveal("999")).resolves.toBe(false);
  expect(timeline.entries).toHaveLength(50);
  expect(timeline.before).toBe("250");
  timeline.destroy();
});

test.each(["unmarked", "closed"])(
  "refresh finds a new mark on a visible %s historical message",
  async (previous) => {
    const old = { ...message(1), kind: "bot_reply" as const };
    const closed = {
      ...old,
      todo:
        previous === "closed"
          ? { state: "done" as const, by: "user" as const, at: old.created_at }
          : undefined,
    };
    const reopened = {
      ...old,
      todo: { state: "open" as const, by: "bot" as const, at: "2026-11-21T08:00:00Z" },
    };
    const latest = page([message(2)], "older");
    vi.spyOn(testDevice.api, "getBotMessages")
      .mockResolvedValueOnce(latest)
      .mockResolvedValueOnce(page([closed], null))
      .mockResolvedValueOnce({ ...latest, open_todo_count: 1, main_open_todo_count: 1 })
      .mockResolvedValueOnce(page([reopened], null));
    const timeline = new BotTimeline(testDevice, "bot");
    timeline.refresh();
    await waitFor(() => expect(timeline.entries).toHaveLength(1));
    timeline.loadOlder();
    await waitFor(() => expect(timeline.entries[0]).toEqual(closed));
    timeline.setVisible([old.id]);
    timeline.refresh();
    await waitFor(() => expect(timeline.entries[0]).toEqual(reopened));
    expect(timeline.openTodoCount).toBe(1);
    timeline.destroy();
  },
);

test("a live topic reply updates its opening card without entering the feed", async () => {
  const root = message(1);
  const reply = message(2);
  const topic = {
    id: "topic",
    bot_id: "bot",
    title: "Release",
    color: "blue",
    pinned: false,
    status: "open",
    archived_at: null,
    root_message_id: root.id,
    work_status: { kind: "idle" },
    summary: null,
    summary_updated_at: null,
    root_summary: root.content,
    created_at: root.created_at,
    last_activity_at: root.created_at,
    open_todo_count: 0,
    message_count: 1,
    reply_count: 0,
    latest_reply: null,
  } as const;
  let latest = page([{ ...root, root_topic: topic }], null);
  const fetch = vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => latest);
  const timeline = new BotTimeline(testDevice, "bot");
  try {
    timeline.refresh();
    await waitFor(() => expect(timeline.entries).toHaveLength(1));
    const updated = {
      ...topic,
      message_count: 2,
      reply_count: 1,
      latest_reply: { ...reply, summary: "Ready" },
    };
    latest = page([{ ...root, root_topic: updated }], null);
    fetch.mockClear();
    timeline.message({ ...reply, topics: [topic] });
    expect(timeline.entries).toEqual([{ ...root, root_topic: topic }]);
    expect(fetch).not.toHaveBeenCalled();
    timeline.setVisible([root.id]);
    await waitFor(() => expect(timeline.entries).toEqual([{ ...root, root_topic: updated }]));
  } finally {
    timeline.destroy();
  }
});

test("a new epoch starts sync immediately and drops the old response", async () => {
  const old = Promise.withResolvers<BotMessagePage>();
  const read = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockReturnValueOnce(old.promise)
    .mockResolvedValue(page([message(2)], null));
  const timeline = new BotTimeline(testDevice, "wake");
  timeline.setOpenEpoch(1);
  timeline.setOpenEpoch(2);
  expect(read.mock.calls[0][2]?.aborted).toBe(true);
  await waitFor(() => expect(timeline.entries.map((row) => row.id)).toEqual(["2"]));
  old.resolve(page([message(1)], null));
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(timeline.entries.map((row) => row.id)).toEqual(["2"]);
  timeline.destroy();
});

test("stream bursts during one fetch keep a single trailing snapshot with the last message", async () => {
  vi.useFakeTimers();
  const pending = Promise.withResolvers<BotMessagePage>();
  const fetch = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockReturnValueOnce(pending.promise)
    .mockResolvedValue(page([message(1), message(2)], null));
  const timeline = new BotTimeline(testDevice, "stream");
  try {
    timeline.setOpenEpoch(1);
    timeline.streamRefresh();
    await vi.advanceTimersByTimeAsync(100);
    timeline.streamRefresh(true);
    timeline.message(message(2), false, true);
    expect(fetch).toHaveBeenCalledOnce();
    pending.resolve(page([message(1)], null));
    await vi.advanceTimersByTimeAsync(150);
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(timeline.entries).toEqual([message(1), message(2)]);
  } finally {
    timeline.destroy();
  }
});
