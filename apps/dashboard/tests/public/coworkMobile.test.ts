import userEvent from "@testing-library/user-event";
import { CoworkApi } from "../../src/features/cowork/api";
import { languagePreference } from "$lib/i18n";
import "../shallowRouting";
import { toast } from "svelte-sonner";
import { pushState } from "$app/navigation";
import { render, screen, fireEvent, within, waitFor } from "@testing-library/svelte";
import { afterEach, beforeAll, expect, onTestFinished, test, vi } from "vitest";
import MobileSettingsHost from "../components/layout/MobileSettingsHost.svelte";
import MobileDevicePage from "../../src/views/mobile/settings/MobileDevicePage.svelte";
import * as context from "../../src/features/cowork/context";
import { createSummaryStore } from "../../src/features/cowork/summaryStore.svelte";
import type { InboxSummary, InboxItem, Team } from "../../src/features/cowork/types";

const team: Team = {
  id: "team",
  name: "Studio",
  slug: "studio",
  role: "owner",
  member_count: 1,
  pending_inbox_count: 1,
  allow_permanent_invites: false,
  last_channel_id: "general",
};
const item: InboxItem = {
  team_id: team.id,
  channel_id: "general",
  channel_name: "general",
  owner_user_id: "me",
  request_id: "r1",
  source_message_id: "m1",
  latest_message_version: 1,
  target_device_id: "device",
  target_local_bot_id: "local",
  target_team_bot_id: "bot",
  target_bot_name: "Helper",
  sender_user_id: "ada",
  sender_display_name: "Ada",
  sender_role: "member",
  snapshot_body: "Draft",
  latest_body: "Draft",
  source_edited: false,
  is_self_trigger: false,
  status: "pending",
  created_at: "2026-12-02T00:00:00Z",
};
beforeAll(async () => {
  await import("../../src/features/cowork/mobile/MobileTeamScreen.svelte");
});
afterEach(() => vi.restoreAllMocks());
function devicePage() {
  pushState("/studio/settings", {});
  render(MobileSettingsHost, { page: MobileDevicePage });
}
async function publicMode(enabled = true) {
  const data: InboxSummary = {
    teams: [team],
    pending_items: [item],
    attention_items: [],
    in_progress_items: [],
    completed_count: 0,
    total_pending_count: 1,
    total_unread_attention_count: 0,
  };
  const summary = createSummaryStore(
    new CoworkApi(vi.fn().mockImplementation(async () => structuredClone(data))),
  );
  const snapshot = {
    team,
    channels: [
      { id: "general", name: "general", slug: "general", kind: "channel", last_read_seq: 0 },
    ],
    active_requests: [],
    members: [
      { user_id: "me", display_name: "Morgan", role: "owner" },
      { user_id: "ada", display_name: "Ada", role: "member" },
    ],
    bots: [{ id: "bot", name: "Helper", owner_user_id: "me", work_status: "idle" }],
    online_user_ids: [],
    my_presence_preference: "online",
    my_default_bot: { bot: null },
  };
  const dm = {
    id: "ada-dm",
    name: "",
    slug: "",
    kind: "dm",
    peer_user_id: "ada",
    last_read_seq: 0,
  };
  const cowork = vi.fn(async (path: string, body?: { peer_user_id?: string }) => {
    if (path === "/teams/team/dms" && body?.peer_user_id === "ada") {
      snapshot.channels.push(dm);
      return dm;
    }
    if (path.endsWith("/invites"))
      return { invites: [{ id: "link", code: "Ab_cd12345", label: "Workshop", use_count: 0 }] };
    if (path.includes("/snapshot")) return snapshot;
    if (path.includes("/messages?")) return { messages: [], request_updates: [], sync_seq: 1 };
    if (path.endsWith("/messages"))
      return {
        sync_seq: 1,
        messages: [
          {
            id: "m1",
            seq: 1,
            body: "Draft",
            sender_user_id: "ada",
            created_at: item.created_at,
            mentions: [],
            requests: [
              { ...item, close_reason: null },
              { ...item, request_id: "completed", status: "returned", close_reason: null },
            ],
          },
        ],
      };
    return {};
  });
  const deliver = vi.fn();
  const close = vi.fn();
  const access = {
    enabled,
    summary,
    api: new CoworkApi(cowork),
    deliver,
    userId: "me",
    connectTeamWs: vi.fn(
      (_id: string, handlers: import("../../src/features/cowork/types").TeamWsHandlers) => {
        handlers.onOpen?.();
        return { close };
      },
    ),
  } as unknown as ReturnType<typeof context.useCowork>;
  vi.spyOn(context, "tryUseCowork").mockReturnValue(access);
  vi.spyOn(context, "useCowork").mockReturnValue(access);
  await summary.refresh();
  return { data, summary, deliver, close, cowork };
}

test("Team shows pending channel groups until the snapshot supplies navigation", async () => {
  const { cowork } = await publicMode();
  const fetch = cowork.getMockImplementation()!;
  const pending = Promise.withResolvers<void>();
  cowork.mockImplementation(async (path, body) => {
    if (path.includes("/snapshot")) await pending.promise;
    return fetch(path, body);
  });
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  expect(await screen.findByTestId("loading-channel")).toBeVisible();
  expect(screen.getByTestId("loading-dm")).toBeVisible();
  expect(screen.queryByTestId("team-channel-general")).toBeNull();
  pending.resolve();
  expect(await screen.findByTestId("team-channel-general")).toBeVisible();
  expect(screen.queryByTestId("loading-channel")).toBeNull();
  expect(screen.queryByTestId("loading-dm")).toBeNull();
});

test("local Device screen exposes only its existing tabs and settings", () => {
  const required = vi.spyOn(context, "useCowork");
  devicePage();
  expect(screen.getByRole("button", { current: "page" })).toBeInTheDocument();
  expect(screen.queryByTestId("mobile-team-entry")).toBeNull();
  expect(required).not.toHaveBeenCalled();
});

test("only pending deliveries mark the Device icon across the four tabs", async () => {
  const { data, summary } = await publicMode();
  devicePage();
  const device = screen.getByRole("button", { current: "page" });
  const nav = device.closest("nav")!;
  expect(within(nav).getAllByRole("button")).toHaveLength(4);
  expect(within(nav).getAllByTestId("pending-team-messages")).toHaveLength(1);
  expect(within(device).getByTestId("pending-team-messages")).toBeInTheDocument();
  data.total_pending_count = 0;
  data.total_unread_attention_count = 2;
  await summary.refresh();
  expect(device).toBeVisible();
  expect(within(nav).queryByTestId("pending-team-messages")).toBeNull();
});

test("Device pushes Team, Messages and Channel overlays and only taps confirm delivery", async () => {
  languagePreference.set("zh-CN");
  onTestFinished(() => languagePreference.set("system"));
  const { deliver, close } = await publicMode();
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  await fireEvent.click(await screen.findByTestId("team-messages"));
  expect(screen.queryByRole("button", { current: "page" })).toBeNull();
  const layers = document.querySelectorAll(".mobile-screen");
  expect(layers).toHaveLength(2);
  const card = within(layers[1] as HTMLElement).getByRole("article");
  const confirm = within(card).getByTestId("confirm-delivery");
  expect(confirm).toHaveClass("h-11");
  expect(within(card).getByTestId("dismiss-delivery")).toHaveClass("h-11");
  await fireEvent.pointerDown(confirm, {
    pointerType: "touch",
    pointerId: 1,
    isPrimary: true,
    clientX: 50,
  });
  await fireEvent.pointerUp(confirm, {
    pointerType: "touch",
    pointerId: 1,
    isPrimary: true,
    clientX: 190,
  });
  await fireEvent.click(confirm, { detail: 1 });
  expect(deliver).not.toHaveBeenCalled();
  await fireEvent.pointerDown(confirm, { pointerId: 2, clientX: 50 });
  await fireEvent.pointerUp(confirm, { pointerId: 2, clientX: 50 });
  await fireEvent.click(confirm, { detail: 1 });
  expect(deliver).toHaveBeenCalledTimes(1);
  await fireEvent.click(within(layers[1] as HTMLElement).getByTestId("mobile-back"));
  await waitFor(() => expect(document.querySelectorAll(".mobile-screen")).toHaveLength(1));
  await fireEvent.click(await screen.findByTestId("team-channel-general"));
  const channel = document.querySelectorAll(".mobile-screen")[1] as HTMLElement;
  const send = await within(channel).findByTestId("confirm-delivery");
  const message = send.closest("article")!;
  expect(within(message).getByText("Draft")).toBeVisible();
  expect(message.querySelectorAll('[data-slot="badge"]')).toHaveLength(1);
  expect(send).toHaveClass("min-h-11");
  expect(within(channel).getByTestId("dismiss-delivery")).toHaveClass("min-h-11");
  await fireEvent.click(within(channel).getByTestId("mobile-back"));
  await waitFor(() => expect(channel).not.toBeInTheDocument());
  await fireEvent.click(screen.getByTestId("mobile-back"));
  await waitFor(() => expect(close).toHaveBeenCalled());
});

test("opening an attention row reads the visible message and edge-swipe returns to Messages", async () => {
  const { data, summary, cowork, deliver } = await publicMode();
  data.attention_items = [
    {
      id: "attention",
      user_id: "me",
      team_id: team.id,
      channel_id: "general",
      channel_name: "general",
      attention_kind: "mention",
      message_id: "m1",
      message_seq: 1,
      actor_user_id: "ada",
      actor_display_name: "Ada",
      preview_text: "@me please review",
      unread_count: 1,
      sync_seq: 1,
      created_at: item.created_at,
      updated_at: item.created_at,
    },
  ];
  await summary.refresh();
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  await fireEvent.click(await screen.findByTestId("team-messages"));
  await fireEvent.click(screen.getByRole("tab", { selected: false }));
  const mention = within(await screen.findByRole("tabpanel")).getByRole("button");
  expect(mention).toHaveTextContent(data.attention_items[0].preview_text);
  await fireEvent.click(mention);
  const channel = document.querySelectorAll<HTMLElement>(".mobile-screen")[2];
  const message = await within(channel).findByRole("article");
  const feed = message.parentElement!;
  vi.spyOn(feed, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 60, 390, 600));
  vi.spyOn(message, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 80, 390, 64));
  await fireEvent.scroll(feed);
  expect(cowork).toHaveBeenCalledWith(
    "/teams/team/channels/general/read",
    { seq: 1 },
    expect.anything(),
  );
  const pointer = { pointerId: 7, pointerType: "touch", isPrimary: true };
  await fireEvent.pointerDown(channel, { ...pointer, clientX: 5 });
  await fireEvent.pointerUp(channel, { ...pointer, clientX: 110 });
  await waitFor(() => expect(channel).not.toBeInTheDocument());
  expect(mention).toBeVisible();
  expect(deliver).not.toHaveBeenCalled();
});

test("disabled Cowork hides the mobile Team entry and pending badge", async () => {
  const { cowork } = await publicMode(false);
  devicePage();
  expect(screen.getByRole("button", { current: "page" })).toBeInTheDocument();
  expect(screen.queryByTestId("mobile-team-entry")).toBeNull();
  expect(screen.queryByTestId("pending-team-messages")).toBeNull();
  expect(cowork).not.toHaveBeenCalled();
});

test("tapping another member opens their DM and Back restores the original channel", async () => {
  await publicMode();
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  await fireEvent.click(await screen.findByTestId("team-channel-general"));
  await screen.findByTestId("channel-composer-general");
  await fireEvent.click(screen.getByTestId("channel-members"));
  const roster = within(await screen.findByRole("dialog"));
  expect(roster.getByText("Helper").closest("button")).toBeNull();
  await fireEvent.click(roster.getByTestId("message-member-ada"));
  const dm = await screen.findByTestId("channel-composer-ada-dm");
  await fireEvent.click(
    within(dm.closest<HTMLElement>(".mobile-screen")!).getByTestId("mobile-back"),
  );
  await waitFor(() => expect(dm).not.toBeInTheDocument());
  expect(within(screen.getByTestId("channel-composer-general")).getByRole("textbox")).toBeVisible();
});

test("team settings loads invites on opening the list and Back restores the team", async () => {
  const { cowork } = await publicMode();
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  await fireEvent.click(await screen.findByTestId("team-switcher"));
  const switcher = within(await screen.findByRole("dialog"));
  await fireEvent.click(switcher.getByTestId("team-settings"));
  const invites = await screen.findByTestId("team-invite-links");
  const settings = invites.closest<HTMLElement>(".mobile-screen")!;
  expect(cowork.mock.calls.some(([path]) => path.endsWith("/invites"))).toBe(false);
  await fireEvent.click(invites);
  const copy = await screen.findByTestId("copy-invite-link");
  expect(cowork).toHaveBeenCalledWith("/teams/team/invites", undefined, {
    signal: expect.any(AbortSignal),
  });
  const user = userEvent.setup();
  await user.click(copy);
  expect(await navigator.clipboard.readText()).toBe(location.origin + "/teams/join/Ab_cd12345");
  await fireEvent.click(
    within(copy.closest<HTMLElement>(".mobile-screen")!).getByTestId("mobile-back"),
  );
  await waitFor(() => expect(copy).not.toBeInTheDocument());
  await fireEvent.click(within(settings).getByTestId("mobile-back"));
  await waitFor(() => expect(invites).not.toBeInTheDocument());
  expect(screen.getByTestId("team-channel-general")).toBeVisible();
});

test("changing presence returns to the roster and restores the previous choice on failure", async () => {
  const { cowork } = await publicMode();
  devicePage();
  await fireEvent.click(screen.getByTestId("mobile-team-entry"));
  await fireEvent.click(await screen.findByTestId("team-channel-general"));
  await screen.findByTestId("channel-composer-general");
  await fireEvent.click(screen.getByTestId("channel-members"));
  const roster = within(await screen.findByRole("dialog"));
  const orderedMembers = ["Morgan", "Helper", "Ada"].map((name) => roster.getByText(name));
  expect(roster.getAllByText(/^(Morgan|Helper|Ada)$/)).toEqual(orderedMembers);
  const self = roster.getByTestId("my-presence");
  const peer = roster.getByTestId("message-member-ada");
  expect(peer.querySelector('[data-slot="presence-indicator"]')).toBeNull();
  expect(self.querySelector('[data-slot="presence-indicator"]')).toBeVisible();
  await fireEvent.click(self);
  const picker = within(await screen.findByRole("group"));
  expect(picker.getByRole("radio", { checked: true })).toHaveAttribute("value", "online");
  const request = Promise.withResolvers<never>();
  cowork.mockImplementationOnce(() => request.promise);
  await fireEvent.click(picker.getByRole("radio", { checked: false }));
  await waitFor(() => expect(self).toHaveAttribute("aria-expanded", "false"));
  expect(self).toHaveAttribute("data-preference", "invisible");
  expect(self).toBeVisible();
  expect(self.querySelector('[data-slot="presence-indicator"]')).toBeVisible();
  expect(roster.getAllByText(/^(Morgan|Helper|Ada)$/)).toEqual(orderedMembers);
  expect(cowork).toHaveBeenCalledWith(
    "/teams/team/me/presence",
    { preference: "invisible" },
    { method: "PATCH", signal: expect.any(AbortSignal) },
  );
  const error = vi.spyOn(toast, "error");
  request.reject(new Error("Unavailable"));
  await waitFor(() => expect(self).toHaveAttribute("data-preference", "online"));
  expect(self).toBeEnabled();
  expect(error).toHaveBeenCalled();
});
