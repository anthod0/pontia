import { CoworkApi } from "../../src/features/cowork/api";
import userEvent from "@testing-library/user-event";
import ForumView from "../../src/features/cowork/ForumView.svelte";
import Channel from "../../src/features/cowork/Channel.svelte";
import { teamPresence } from "../../src/features/cowork/presence.svelte";
import { languagePreference } from "$lib/i18n";
import "../shallowRouting";
import {
  fireEvent,
  render,
  screen,
  setup as setupRender,
  waitFor,
  within,
} from "@testing-library/svelte";
import { afterEach, expect, onTestFinished, test, vi } from "vitest";
import { toast } from "svelte-sonner";
import { dispatchShortcut } from "$lib/shortcuts/dispatch";
import { navigate } from "$lib/navigation";
import * as context from "../../src/features/cowork/context";
import * as host from "../../src/device/hostContext";
import { createSummaryStore } from "../../src/features/cowork/summaryStore.svelte";
import type { InboxItem, InboxSummary } from "../../src/features/cowork/types";
import { Provider as SidebarProvider } from "$lib/components/ui/sidebar";
import TeamEntry from "../../src/features/cowork/TeamEntry.svelte";
import TeamMessagesTab from "../../src/features/cowork/TeamMessagesTab.svelte";
import SessionPanelHarness from "../components/SessionPanelHarness.svelte";
import { testDevice } from "../deviceFixture";

vi.mock("$lib/navigation", async (original) => ({
  ...(await original()),
  navigate: vi.fn(),
}));

afterEach(() => vi.restoreAllMocks());

function setup(teams = true, enabled = true) {
  const data: InboxSummary = {
    teams: teams
      ? [
          {
            id: "one",
            name: "One",
            slug: "one",
            member_count: 1,
            role: "member",
            last_channel_id: "general",
            pending_inbox_count: 0,
          },
        ]
      : [],
    pending_items: [],
    attention_items: [],
    in_progress_items: [],
    completed_count: 0,
    total_pending_count: 0,
    total_unread_attention_count: 0,
  };
  const summary = createSummaryStore(
    new CoworkApi(vi.fn().mockImplementation(async () => structuredClone(data))),
  );
  const request = vi.fn();
  const access = {
    enabled,
    summary,
    deliver: vi.fn(),
    api: new CoworkApi(request),
  } as unknown as ReturnType<typeof context.useCowork>;
  vi.spyOn(context, "useCowork").mockReturnValue(access);
  vi.spyOn(context, "tryUseCowork").mockReturnValue(access);
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    devices: [],
  } as unknown as host.DashboardHost);
  return { data, summary, access, request };
}

function item(index: number): InboxItem {
  return {
    team_id: "one",
    channel_id: "general",
    channel_name: "General",
    owner_user_id: "me",
    request_id: String(index),
    source_message_id: String(index),
    latest_message_version: 1,
    target_device_id: "device",
    target_local_bot_id: index === 6 ? "current" : "other",
    target_team_bot_id: "bot",
    target_bot_name: "Bot",
    sender_user_id: "alice",
    sender_display_name: "Alice",
    sender_role: "member",
    snapshot_body: "Message " + index,
    latest_body: "Message " + index,
    source_edited: false,
    is_self_trigger: false,
    status: "pending",
    created_at: "2026-12-02T00:00:00Z",
  };
}

test("channel delivery uses the reviewed snapshot and owners can delete others' messages and bot replies", async () => {
  const { access, data, request: transport } = setup();
  vi.spyOn(context, "useCowork").mockReturnValue({ ...access, userId: "me" });
  const request = item(1);
  data.pending_items = [request];
  await access.summary.refresh();
  const original = { ...request, close_reason: null };
  const latest = { ...original, latest_message_version: 2 };
  const team = { ...data.teams[0], role: "owner" as const };
  const channel = {
    id: "general",
    kind: "channel" as const,
    name: "general",
    slug: "general",
    peer_user_id: null,
    topic: null,
    is_default: 0,
    created_at: request.created_at,
    last_message_seq: 2,
    last_read_seq: 2,
    unread_count: 0,
    unread_mention_count: 0,
  };
  const snapshot = {
    team,
    channels: [channel],
    members: [],
    bots: [],
    active_requests: [latest],
    sync_seq: 3,
    online_user_ids: [],
    my_default_bot: { bot: null, pending_proxy_count: 0 },
    my_presence_preference: "online" as const,
  };
  const message = {
    id: "source",
    seq: 1,
    body: "Source",
    sender_user_id: "alice",
    created_at: request.created_at,
    mentions: [],
    requests: [original],
  };
  transport.mockImplementation(async (path) =>
    path.includes("/messages?")
      ? { sync_seq: 2, messages: [], request_updates: [] }
      : path.endsWith("/messages")
        ? {
            sync_seq: 2,
            messages: [
              message,
              {
                ...message,
                seq: 2,
                id: "reply",
                kind: "bot_return",
                sender_user_id: "me",
                body: "Reply",
                requests: [],
              },
            ],
          }
        : { items: [{ ...request }] },
  );
  const receiptKey = context.receiptKey(request.request_id);
  localStorage.setItem(receiptKey, JSON.stringify({ local_bot_message_id: "accepted" }));
  onTestFinished(() => localStorage.removeItem(receiptKey));
  vi.mocked(access.deliver).mockImplementationOnce(async () => {
    localStorage.removeItem(receiptKey);
    throw new context.CoworkError(409, "version_conflict");
  });
  await setupRender();
  render(
    Channel,
    {
      team,
      channel,
      channelId: channel.id,
      snapshot,
      subscribe: () => () => {},
      calibrate: vi.fn(),
      onUpdated: vi.fn(),
      presence: teamPresence(access.api, vi.fn(), new AbortController().signal),
    },
    { wrapper: SidebarProvider },
  );
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Retry receipt" }));
  expect(await screen.findByRole("button", { name: "Send to bot" })).toBeEnabled();
  expect(access.deliver).toHaveBeenCalledWith(expect.anything(), request, latest);
  for (const row of screen.getAllByRole("article")) {
    within(row).getByRole("button", { name: "Message actions" }).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Delete", { exact: true })).toBeInTheDocument();
    expect(screen.queryByText("Edit", { exact: true })).toBeNull();
    await user.keyboard("{Escape}");
  }
});

test("renders opening and reply previews from the snapshot", async () => {
  const { data, request } = setup();
  const created_at = new Date().toISOString();
  const topics = ["Opening text", "", null, "Ignored opening"].map((opening_preview, i) => ({
    id: String(i),
    name: "Topic " + i,
    created_at,
    opening_preview,
    latest_reply: i === 3 ? { body: "Latest reply", created_at } : null,
  }));

  await setupRender();
  render(ForumView, {
    takeInitialFeed: () => ({ channel_id: "forum", topics, next_cursor: null }),
    team: data.teams[0],
    channel: {
      id: "forum",
      name: "Forum",
      kind: "forum",
      slug: null,
      topic: null,
      is_default: 0,
      created_at,
      last_message_seq: 0,
      last_read_seq: 0,
      unread_count: 0,
      unread_mention_count: 0,
      peer_user_id: null,
    },
    subscribe: () => () => {},
  });
  for (const text of ["Opening text", "Attachment", "Message deleted", "Latest reply"])
    expect(await screen.findByText(text)).toBeInTheDocument();
  expect(request).not.toHaveBeenCalled();
});

test("starts the requested channel feed while its team snapshot is pending", async () => {
  const { data, request } = setup();
  const page = Promise.withResolvers<unknown>();
  request.mockImplementation((path) =>
    path.endsWith("/messages") ? page.promise : Promise.resolve({ items: [] }),
  );
  await setupRender();
  const view = render(
    Channel,
    {
      team: data.teams[0],
      channelId: "general",
      subscribe: () => () => {},
      calibrate: vi.fn(),
      onUpdated: vi.fn(),
    },
    { wrapper: SidebarProvider },
  );
  await waitFor(() =>
    expect(request).toHaveBeenCalledWith("/teams/one/channels/general/messages", undefined, {
      signal: expect.any(AbortSignal),
    }),
  );
  expect(screen.getByRole("status", { name: "Loading messages…" })).toBeVisible();
  expect(screen.getByRole("complementary", { name: "Members" })).toHaveAttribute(
    "aria-busy",
    "true",
  );
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  const signal = request.mock.calls.find(([path]) => path.endsWith("/messages"))![2].signal;
  view.unmount();
  expect(signal.aborted).toBe(true);
  page.resolve({ messages: [], sync_seq: 1 });
});

test("the team link keeps its label without an unread indicator", async () => {
  languagePreference.set("zh-CN");
  onTestFinished(() => languagePreference.set("system"));
  const { data, summary } = setup();
  data.teams[0].slug = "first-team";
  data.total_pending_count = 2;
  data.total_unread_attention_count = 1;
  await setupRender();
  render(TeamEntry, {}, { wrapper: SidebarProvider });
  expect(screen.getByRole("link", { name: "Team", exact: true })).toHaveAttribute("href", "/teams");
  await summary.refresh();
  expect(screen.queryByRole("img", { name: "Unread" })).not.toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Team" })).toHaveTextContent(/^Team$/);
  expect(await screen.findByRole("link", { name: "Team", exact: true })).toHaveAttribute(
    "href",
    "/teams/first-team",
  );
});

test("current-device Bot deliveries come first and ignoring one reveals the next pending card", async () => {
  const { data, summary, request } = setup();
  data.pending_items = Array.from({ length: 7 }, (_, i) => item(i));
  data.pending_items[0].target_local_bot_id = "current";
  data.pending_items[0].target_device_id = "other-device";
  await summary.refresh();
  render(TeamMessagesTab, { currentDeviceId: "device", currentBotId: "current" });
  const cards = screen.getAllByRole("article");
  expect(cards).toHaveLength(5);
  expect(cards[0]).toHaveTextContent("Message 6");
  expect(cards[0]).toHaveTextContent("Current bot");
  expect(cards[1]).not.toHaveTextContent("Current bot");
  expect(screen.getByRole("link", { name: "View 2 more on the team page" })).toHaveAttribute(
    "href",
    "/teams",
  );
  await fireEvent.click(within(cards[0]).getByRole("button", { name: "Dismiss" }));
  expect(request).toHaveBeenCalledWith(
    "/teams/one/requests/6/dismiss",
    {},
    {
      method: "POST",
    },
  );
  expect(await screen.findByText("Message 4")).toBeInTheDocument();
  expect(screen.queryByText("Message 6")).toBeNull();
});

test("an offline delivery stays pending and its successful retry links to the delivered Bot message", async () => {
  const { access, data, summary } = setup();
  data.pending_items = [item(1)];
  const target = {
    id: "device",
    name: "Laptop",
    handle: "laptop",
    state: "offline",
    runtime: null,
  } as const;
  vi.mocked(host.useDashboardHost).mockReturnValue({
    devices: [target],
  } as unknown as host.DashboardHost);
  await summary.refresh();
  vi.mocked(access.deliver)
    .mockRejectedValueOnce(
      new Error("The device is offline. Send to the bot when it is back online."),
    )
    .mockResolvedValueOnce("delivered-id");
  const offline = vi.spyOn(toast, "error");
  const success = vi.spyOn(toast, "success");
  render(TeamMessagesTab);
  const send = screen.getByRole("button", { name: "Send to bot" });
  await fireEvent.click(send);
  expect(offline).toHaveBeenCalledWith(
    "The device is offline. Send to the bot when it is back online.",
  );
  expect(screen.getByText("Message 1")).toBeInTheDocument();
  await fireEvent.click(send);
  expect(screen.queryByRole("article")).toBeNull();
  expect(success).toHaveBeenCalledWith("Sent to Bot", {
    action: { label: "View", onClick: expect.any(Function) },
  });
  const action = success.mock.calls[0][1]?.action;
  if (!action || !("onClick" in action)) throw new Error("Expected delivery toast action");
  action.onClick(new MouseEvent("click"));
  expect(navigate).toHaveBeenCalledWith(
    "/bots/other",
    { message: "delivered-id" },
    { scope: "/laptop" },
  );
});

test.each(["local", "public without teams", "public with teams", "public disabled"])(
  "%s resolves a team panel deep link",
  async (mode) => {
    const { summary } = setup(mode !== "public without teams", mode !== "public disabled");
    if (mode === "local") vi.spyOn(context, "tryUseCowork").mockReturnValue(null);
    await summary.refresh();
    vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([]);
    vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
      agent_node: null,
      has_related_workflows: false,
    });
    history.replaceState({}, "", "/laptop/chat/session-1?panel=team");
    render(SessionPanelHarness);
    await screen.findByRole("tab", { name: "Artifacts" });
    if (mode === "public with teams") {
      expect(screen.getByRole("tab", { name: "Team messages" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    } else {
      expect(screen.queryByRole("tab", { name: "Team messages" })).toBeNull();
      expect(screen.getByRole("tab", { name: "Artifacts" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
      expect(context.useCowork).not.toHaveBeenCalled();
      const shortcut = new KeyboardEvent("keydown", {
        code: "KeyY",
        altKey: true,
        cancelable: true,
      });
      dispatchShortcut(shortcut);
      expect(shortcut.defaultPrevented).toBe(false);
    }
  },
);

test("the team shortcut opens a Bot-owned Session's panel with its deliveries first", async () => {
  const { data, summary } = setup();
  data.pending_items = [item(1), item(6)];
  data.pending_items[1].target_device_id = testDevice.id;
  await summary.refresh();
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
    agent_node: null,
    has_related_workflows: false,
  });
  history.replaceState({}, "", "/laptop/chat/session-1");
  render(SessionPanelHarness, { botId: "current" });
  await screen.findByRole("button", { name: "Sidebar" });
  dispatchShortcut(new KeyboardEvent("keydown", { code: "KeyY", altKey: true }));
  const cards = await screen.findAllByRole("article");
  expect(cards[0]).toHaveTextContent("Message 6");
  expect(location.search).toBe("?panel=team");
});

test("previewing or downloading a pending attachment leaves delivery pending", async () => {
  const { data, summary, access } = setup();
  const pending = item(1);
  pending.attachments_json = JSON.stringify([
    { id: "notes", filename: "notes.txt", size_bytes: 5, content_type: "text/plain" },
  ]);
  data.pending_items = [pending];
  access.readFile = vi.fn().mockResolvedValue(new Response("draft"));
  access.downloadFile = vi.fn().mockResolvedValue(undefined);
  await summary.refresh();
  render(TeamMessagesTab, {});
  await fireEvent.click(screen.getByRole("button", { name: /^notes.txt/ }));
  const dialog = await screen.findByRole("dialog");
  expect(await within(dialog).findByText("draft")).toBeVisible();
  await fireEvent.click(within(dialog).getByRole("button", { name: "Download" }));
  expect(access.downloadFile).toHaveBeenCalledWith("one", "notes");
  expect(access.deliver).not.toHaveBeenCalled();
});

test("oversized Cowork media offers download without reading the attachment", async () => {
  const { data, summary, access } = setup();
  const pending = item(1);
  pending.attachments_json = JSON.stringify([
    {
      id: "clip",
      filename: "clip.mov",
      size_bytes: 26 * 1024 * 1024,
      content_type: "application/octet-stream",
    },
  ]);
  data.pending_items = [pending];
  access.readFile = vi.fn();
  access.downloadFile = vi.fn().mockResolvedValue(undefined);
  await summary.refresh();
  render(TeamMessagesTab, {});
  await fireEvent.click(screen.getByRole("button", { name: /^clip.mov/ }));
  const dialog = await screen.findByRole("dialog");
  expect(await within(dialog).findByText(/25 MiB/)).toBeVisible();
  expect(access.readFile).not.toHaveBeenCalled();
  await fireEvent.click(within(dialog).getByRole("button", { name: "Download" }));
  expect(access.downloadFile).toHaveBeenCalledWith("one", "clip");
});

test("Cowork loads audio only when opened and releases it on close", async () => {
  const { data, summary, access } = setup();
  const pending = item(1);
  pending.attachments_json = JSON.stringify([
    {
      id: "song",
      filename: "song.m4a",
      size_bytes: 8 * 1024 * 1024,
      content_type: "application/octet-stream",
    },
  ]);
  data.pending_items = [pending];
  access.readFile = vi.fn().mockResolvedValue(new Response("audio"));
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:song");
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  await summary.refresh();
  render(TeamMessagesTab, {});
  expect(access.readFile).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: /^song.m4a/ }));
  const dialog = await screen.findByRole("dialog");
  expect(await within(dialog).findByLabelText("song.m4a")).toHaveAttribute("src", "blob:song");
  expect(access.readFile).toHaveBeenCalledOnce();
  await fireEvent.keyDown(dialog, { key: "Escape" });
  await waitFor(() => expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:song"));
});

test("a Cowork PDF opens on demand at the 25 MiB limit", async () => {
  const { data, summary, access } = setup();
  const pending = item(1);
  pending.attachments_json = JSON.stringify([
    {
      id: "pdf",
      filename: "report.pdf",
      size_bytes: 25 * 1024 * 1024,
      content_type: "application/octet-stream",
    },
  ]);
  data.pending_items = [pending];
  access.readFile = vi.fn().mockResolvedValue(new Response(new Uint8Array([0, 255])));
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:cowork");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  await summary.refresh();
  render(TeamMessagesTab, {});
  expect(access.readFile).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: /^report.pdf/ }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByTitle("report.pdf")).toHaveAttribute("src", "blob:cowork");
  await fireEvent.click(dialog.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(revoke).toHaveBeenCalledWith("blob:cowork"));
});
