import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";
import TopicLayout from "../../src/features/cowork/TopicLayout.svelte";
import MobileForumScreen from "../../src/features/cowork/mobile/MobileForumScreen.svelte";
import type { Team, TopicDetail, ChannelSummary } from "../../src/features/cowork/types";
import type { createTeamSession } from "../../src/features/cowork/teamSession.svelte";

const api = vi.hoisted(() => ({ archiveChannel: vi.fn(), reopenTopic: vi.fn(), topics: vi.fn() }));
vi.mock("../../src/features/cowork/context", () => ({
  useCowork: () => ({ api, userId: "reader" }),
}));
beforeEach(() => vi.clearAllMocks());
const team = { id: "team", slug: "team", role: "member" } as Team;
const detail = {
  topic: { id: "topic", created_by: "reader", archived_at: "closed" },
  parent_channel: { archived_at: null },
} as TopicDetail;
const empty = createRawSnippet(() => ({ render: () => "<span></span>" }));
const composer = createRawSnippet(() => ({ render: () => "<textarea></textarea>" }));
const props = { team, detail, heading: empty, children: empty, composer, reload: vi.fn() };

test("the creator can reopen from the closed notice and compose after the update", async () => {
  const view = render(TopicLayout, props);
  expect(screen.queryByRole("textbox")).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "Reopen topic" }));
  expect(api.reopenTopic).toHaveBeenCalledWith("team", "topic");
  await view.rerender({
    ...props,
    detail: { ...detail, topic: { ...detail.topic, archived_at: null } },
  });
  expect(screen.getByRole("textbox")).toBeEnabled();
});

test("the team owner can close another member's topic from the actions menu", async () => {
  render(TopicLayout, {
    ...props,
    team: { ...team, role: "owner" },
    detail: { ...detail, topic: { ...detail.topic, created_by: "other", archived_at: null } },
  });
  const trigger = screen.getByRole("button", { name: "Topic actions" });
  await fireEvent.keyDown(trigger, { key: "ArrowDown" });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Close topic" }));
  expect(api.archiveChannel).toHaveBeenCalledWith("team", "topic");
});

test("another member can read a closed topic but cannot reopen or compose", () => {
  render(TopicLayout, {
    ...props,
    detail: { ...detail, topic: { ...detail.topic, created_by: "other" } },
  });
  expect(screen.queryByRole("button", { name: "Reopen topic" })).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("the topic list opens on active topics and can navigate to a closed topic", async () => {
  api.topics.mockImplementation(async (_team, _parent, _signal, _cursor, status) => ({
    topics: [
      {
        id: status,
        name: status === "closed" ? "Past discussion" : "Current discussion",
        last_message_at: "2026-01-01T00:00:00Z",
      },
    ],
    next_cursor: null,
  }));
  const openTopic = vi.fn();
  render(MobileForumScreen, {
    team,
    channel: { id: "parent" } as ChannelSummary,
    session: { subscribe: () => () => {} } as unknown as ReturnType<typeof createTeamSession>,
    openTopic,
    openNew: vi.fn(),
  });
  await screen.findByRole("button", { name: /Current discussion/ });
  await fireEvent.click(screen.getByRole("button", { name: "Closed topics" }));
  await fireEvent.click(await screen.findByRole("button", { name: /Past discussion/ }));
  expect(openTopic).toHaveBeenCalledWith(expect.objectContaining({ id: "closed" }));
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /Current discussion/ })).toBeNull(),
  );
});
