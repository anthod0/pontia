import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";
import TopicLayout from "../../src/features/cowork/TopicLayout.svelte";
import MobileTopicLayoutHarness from "./MobileTopicLayoutHarness.svelte";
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
  const header = screen.getByRole("banner");
  const reopen = screen
    .getAllByRole("button", { name: "Reopen topic" })
    .find((button) => !header.contains(button))!;
  await fireEvent.click(reopen);
  expect(api.reopenTopic).toHaveBeenCalledWith("team", "topic");
  await view.rerender({
    ...props,
    detail: { ...detail, topic: { ...detail.topic, archived_at: null } },
  });
  expect(screen.getByRole("textbox")).toBeEnabled();
});

async function openActions() {
  const trigger = within(screen.getByRole("banner")).getByRole("button", {
    name: "More topic actions",
  });
  await fireEvent.keyDown(trigger, { key: "ArrowDown" });
  return within(await screen.findByRole("menu"));
}

const openDetail = { ...detail, topic: { ...detail.topic, archived_at: null } };

test("the owner closes another member's topic in the desktop header", async () => {
  const reload = vi.fn();
  render(TopicLayout, {
    ...props,
    reload,
    team: { ...team, role: "owner" },
    detail: { ...openDetail, topic: { ...openDetail.topic, created_by: "other" } },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Close topic" }));
  await waitFor(() => expect(reload).toHaveBeenCalled());
  expect(api.archiveChannel).toHaveBeenCalledWith("team", "topic");
  const menu = await openActions();
  expect(menu.queryByRole("menuitem", { name: "Close topic" })).toBeNull();
  expect(menu.getByRole("menuitem", { name: "Rename topic" })).toBeEnabled();
});

test("the desktop header disables reopening while a request is pending", async () => {
  const pending = Promise.withResolvers<void>();
  api.reopenTopic.mockReturnValueOnce(pending.promise);
  render(TopicLayout, props);
  const reopen = within(screen.getByRole("banner")).getByRole("button", { name: "Reopen topic" });
  await fireEvent.click(reopen);
  expect(reopen).toBeDisabled();
  pending.resolve();
  await waitFor(() => expect(reopen).toBeEnabled());
});

test.each([
  ["desktop", TopicLayout],
  ["mobile", MobileTopicLayoutHarness],
] as const)(
  "%s readers can copy a link but cannot rename, reopen or reply",
  async (_, component) => {
    render(component, {
      ...props,
      detail: { ...detail, topic: { ...detail.topic, created_by: "other" } },
    });
    expect(screen.queryByRole("button", { name: "Reopen topic" })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    const menu = await openActions();
    expect(menu.getByRole("menuitem", { name: "Copy link" })).toBeEnabled();
    expect(menu.queryByRole("menuitem", { name: "Rename topic" })).toBeNull();
    expect(menu.queryByRole("menuitem", { name: "Reopen topic" })).toBeNull();
  },
);

test.each([
  ["Close topic", openDetail, api.archiveChannel],
  ["Reopen topic", detail, api.reopenTopic],
] as const)(
  "the mobile creator can select %s from the header menu",
  async (label, current, action) => {
    render(MobileTopicLayoutHarness, { ...props, detail: current, creatorName: "Lee" });
    const menu = await openActions();
    await fireEvent.click(menu.getByRole("menuitem", { name: label }));
    expect(action).toHaveBeenCalledWith("team", "topic");
  },
);

test("an archived parent disables lifecycle actions on both screens", async () => {
  const archived = {
    ...props,
    detail: { ...detail, parent_channel: { ...detail.parent_channel, archived_at: "archived" } },
  };
  const desktop = render(TopicLayout, archived);
  expect(screen.getByRole("button", { name: "Reopen topic" })).toBeDisabled();
  desktop.unmount();
  render(MobileTopicLayoutHarness, archived);
  const menu = await openActions();
  expect(menu.getByRole("menuitem", { name: "Reopen topic" })).toHaveAttribute(
    "aria-disabled",
    "true",
  );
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
    session: {
      takeInitialFeed: () => undefined,
      subscribe: () => () => {},
    } as unknown as ReturnType<typeof createTeamSession>,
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
