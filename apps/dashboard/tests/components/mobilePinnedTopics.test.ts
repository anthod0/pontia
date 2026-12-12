import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, onTestFinished, test, vi } from "vitest";
import type { BotTopicSummary } from "../../src/api/types";
import MobilePinnedTopics from "../../src/views/mobile/bots/MobilePinnedTopics.svelte";

import { testDevice } from "../deviceFixture";
import MobileBotTopics from "../../src/views/mobile/bots/MobileBotTopics.svelte";

function pinnedTopic(): BotTopicSummary {
  return {
    id: "release",
    title: "Release notes",
    bot_id: "a",
    color: "blue",
    status: "open",
    work_status: { kind: "idle" },
    pinned: true,
    archived_at: null,
    created_at: "2026-12-08",
    last_activity_at: "2026-12-08",
    message_count: 0,
    reply_count: 0,
    open_todo_count: 2,
    root_message_id: null,
    summary: null,
    summary_updated_at: null,
    root_summary: null,
    latest_reply: null,
  };
}

test("hides the entire navigation when no topics are pinned", () => {
  render(MobilePinnedTopics, { topics: [], current: null, onselect: vi.fn() });
  expect(screen.queryByRole("navigation")).toBeNull();
});

test("selects a pinned topic and prioritizes activity over todos", async () => {
  const topics: BotTopicSummary[] = [
    pinnedTopic(),
    { ...pinnedTopic(), id: "design", title: "Design", work_status: { kind: "busy" } },
  ];
  const onselect = vi.fn();
  Element.prototype.scrollIntoView = vi.fn();
  try {
    const { rerender } = render(MobilePinnedTopics, { topics, current: null, onselect });
    const buttons = screen.getAllByRole("button");
    expect(buttons).toHaveLength(2);
    expect(screen.queryByRole("button", { current: "page" })).toBeNull();
    const todo = within(buttons[0]).getByRole("img", { name: "2 open todos" });
    expect(todo).toBeVisible();
    expect(todo).toHaveClass("size-2", "shrink-0");
    const working = within(buttons[1]).getByTitle("Still working");
    expect(working).toBeVisible();
    expect(working.firstElementChild).toHaveClass("size-2", "shrink-0");
    expect(within(buttons[1]).queryByRole("img")).toBeNull();
    await fireEvent.click(buttons[1]);
    expect(onselect).toHaveBeenCalledWith("design");
    await rerender({ current: "design" });
    expect(screen.getByRole("button", { current: "page" })).toBe(buttons[1]);
    expect(buttons[1].scrollIntoView).toHaveBeenCalledOnce();
  } finally {
    delete (Element.prototype as Partial<Element>).scrollIntoView;
  }
});

const bot = {
  bot_id: "a",
  name: "Reviewer",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  reasoning_effort: null,
} as const;

function renderTopics(open: BotTopicSummary[], archived: BotTopicSummary[]) {
  const list = vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (_, filter) => ({
    topics: filter === "open" ? open : archived,
    next_before: null,
  }));
  onTestFinished(() => list.mockRestore());
  render(MobileBotTopics, { bot });
  return list;
}

test("hides the Bot list topic button when both lists are empty", async () => {
  renderTopics([], []);
  await waitFor(() =>
    expect(
      testDevice.queryClient.getQueryState(["bot-topics", "a", "list", "archived"])?.status,
    ).toBe("success"),
  );
  expect(screen.queryByRole("button")).toBeNull();
});

test("keeps the topic button for archived-only Bots", async () => {
  renderTopics(
    [],
    [{ ...pinnedTopic(), pinned: false, status: "archived", archived_at: "2026-12-09" }],
  );
  expect(await screen.findByRole("button", { name: /Reviewer/ })).toBeVisible();
});

test("shows the active count and pinned topic without querying archives", async () => {
  const list = renderTopics([pinnedTopic()], []);
  expect(await screen.findByRole("button", { name: /Reviewer/ })).toHaveTextContent("# 1");
  expect(screen.getByRole("button", { name: /Release notes/ })).toBeVisible();
  expect(list).toHaveBeenCalledOnce();
});
