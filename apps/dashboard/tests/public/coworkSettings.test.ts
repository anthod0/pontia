import { CoworkApi } from "../../src/features/cowork/api";
import { page } from "$app/state";
import { languagePreference } from "$lib/i18n";
import { fireEvent, render, screen, within, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { stubAnchoredPopupLayout } from "../components/anchoredPopup";
import { afterEach, expect, onTestFinished, test, vi } from "vitest";
import * as coworkContext from "../../src/features/cowork/context";
import * as hostContext from "../../src/device/hostContext";
import TeamSettings from "../../src/features/cowork/TeamSettings.svelte";
import InvitePreview from "../../src/features/cowork/InvitePreview.svelte";
import type {
  CoworkOptions,
  Team,
  TeamInvite,
  TeamSnapshot,
} from "../../src/features/cowork/types";

const { goto } = vi.hoisted(() => ({ goto: vi.fn() }));
vi.mock("$app/state", async () => {
  const { SvelteURL } = await import("svelte/reactivity");
  return { page: { url: new SvelteURL("http://localhost/teams/studio/settings"), state: {} } };
});
vi.mock("$app/navigation", () => ({
  goto: (url: URL | string) => {
    goto(url);
    if (url instanceof URL) page.url.href = url.href;
  },
}));
afterEach(() => {
  page.url.hash = "";
  vi.restoreAllMocks();
});

function settings(role: Team["role"], allowPermanentInvites = false) {
  const team = {
    id: "t1",
    slug: "studio",
    avatar_url: null as string | null,
    name: "Studio",
    description: "",
    member_count: 2,
    role,
    allow_permanent_invites: allowPermanentInvites,
  };
  const members = [
    { user_id: "me", display_name: "Alice", role },
    { user_id: "u2", display_name: "Carol", role: role === "owner" ? "member" : "owner" },
  ];
  const snapshot = () =>
    ({
      team: { ...team },
      members: members.map((member) => ({ ...member })),
      bots: [{ id: "b", name: "Helper", owner_user_id: "me" }],
      my_default_bot: { bot: null },
      online_user_ids: [],
      my_presence_preference: "online",
    }) as unknown as TeamSnapshot;
  let invites: Partial<TeamInvite>[] = [];
  const request = vi.fn(
    async (path: string, body?: Record<string, unknown>, options?: CoworkOptions) => {
      switch (path) {
        case "/teams/t1":
          Object.assign(team, body);
          return { ...team };
        case "/teams/t1/avatar":
          team.avatar_url =
            options?.method === "PUT" ? "https://files.pontia.dev/avatar.png" : null;
          return { ...team };
        case "/teams/t1/transfer-owner":
          expect(body).toEqual({ member_user_id: "u2" });
          team.role = "member";
          members[0].role = "member";
          members[1].role = "owner";
          return {};
        case "/teams/t1/invites":
          if (!body) return { invites };
          invites = [
            {
              id: "link",
              label: String(body.label),
              max_uses: Number(body.max_uses),
              code_hint: "abc",
              use_count: 0,
              expires_at: body.expires_at as string | null,
            },
          ];
          return { id: "link", code: "first-abc" };
        case "/teams/t1/invites/link/reset":
          invites = [{ ...invites[0], id: "replacement", code_hint: "xyz" }];
          return { id: "replacement", code: "next-xyz" };
        case "/teams/t1/invites/replacement":
          expect(options?.method).toBe("DELETE");
          invites = [];
          return {};
        default:
          throw Error(path);
      }
    },
  );
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({
    userId: "me",
    api: new CoworkApi(request),
    summary: { refresh: vi.fn() },
  } as unknown as ReturnType<typeof coworkContext.useCowork>);
  vi.spyOn(hostContext, "useDashboardHost").mockReturnValue({
    devices: [],
  } as unknown as hostContext.DashboardHost);
  const settings = render(TeamSettings, {
    data: snapshot(),
    refresh: async () => {
      await settings.rerender({ data: snapshot() });
    },
    onExit: vi.fn(),
  });
  return request;
}

test("owners upload and clear the team avatar from settings", async () => {
  const request = settings("owner");
  stubAnchoredPopupLayout();
  const name = await screen.findByRole("textbox", { name: "Name" });
  await fireEvent.input(name, { target: { value: "Draft" } });
  const file = new File(["png"], "team.png", { type: "image/png" });
  await fireEvent.change(await screen.findByLabelText("Team avatar file"), {
    target: { files: [file] },
  });
  expect(request).toHaveBeenCalledWith("/teams/t1/avatar", file, { method: "PUT" });
  await userEvent.click(await screen.findByRole("button", { name: "Change team avatar" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Remove image" }));
  expect(request).toHaveBeenCalledWith("/teams/t1/avatar", undefined, { method: "DELETE" });
  await screen.findByRole("button", { name: "Upload team avatar" });
  expect(name).toHaveValue("Draft");
  await userEvent.click(screen.getByRole("button", { name: "Discard" }));
  expect(name).toHaveValue("Studio");
  expect(request.mock.calls.some(([, , options]) => options?.method === "PATCH")).toBe(false);
});

test("owners save inline profile edits and recover from a failed save", async () => {
  const request = settings("owner");
  const name = await screen.findByRole("textbox", { name: "Name" });
  const save = screen.getByRole("button", { name: "Save" });
  await fireEvent.input(name, { target: { value: " " } });
  expect(save).toBeDisabled();
  await fireEvent.input(name, { target: { value: " Workshop " } });
  await fireEvent.input(screen.getByRole("textbox", { name: "Description" }), {
    target: { value: "Design" },
  });
  request.mockRejectedValueOnce(new Error("Offline"));
  await userEvent.click(save);
  await screen.findByRole("alert");
  expect(name).toHaveValue(" Workshop ");
  await userEvent.click(save);
  expect(request).toHaveBeenCalledWith(
    "/teams/t1",
    { name: "Workshop", description: "Design" },
    { method: "PATCH" },
  );
  await waitFor(() => expect(save).toBeDisabled());
  expect(name).toHaveValue("Workshop");
});

test("owners manage invitations and other humans and must transfer before leaving", async () => {
  const request = settings("owner");
  await userEvent.click(await screen.findByRole("tab", { name: "Members" }));
  expect(request.mock.calls.some(([path]) => path.endsWith("/invites"))).toBe(false);
  expect(screen.queryByRole("button", { name: "Leave team" })).toBeNull();
  expect(screen.getByRole("button", { name: "Manage Carol" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "Manage Alice" })).toBeNull();
  expect(screen.getAllByRole("list")[0]).not.toHaveTextContent("Helper");
  await userEvent.click(screen.getByRole("tab", { name: "Invites" }));
  await screen.findByRole("button", { name: "New invite link" });
  expect(request).toHaveBeenCalledWith("/teams/t1/invites", undefined, {
    signal: expect.any(AbortSignal),
  });
});

test("members configure their bots and may leave without governance controls", async () => {
  const request = settings("member");
  expect(await screen.findByRole("button", { name: "Configure" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Leave team" })).toBeEnabled();
  expect(screen.queryByRole("heading", { name: "Invite links" })).toBeNull();
  expect(
    screen.queryByRole("button", {
      name: /Manage|Save|Archive|Delete|team avatar/,
    }),
  ).toBeNull();
  expect(request.mock.calls.some(([path]) => path.endsWith("/invites"))).toBe(false);
});

test("ownership changes only after confirmation and unlocks leaving", async () => {
  stubAnchoredPopupLayout();
  const request = settings("owner");
  const user = userEvent.setup();
  await user.click(await screen.findByRole("tab", { name: /Members/ }));
  await user.click(await screen.findByRole("button", { name: "Manage Carol" }));
  await user.click(await screen.findByRole("menuitem", { name: "Transfer ownership…" }));
  const confirmation = await screen.findByRole("alertdialog", {
    name: "Transfer Studio to Carol?",
  });
  expect(request.mock.calls.some(([path]) => path.endsWith("/transfer-owner"))).toBe(false);
  await user.click(within(confirmation).getByRole("button", { name: "Transfer ownership" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Leave team" })).toBeEnabled());
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.queryByRole("button", { name: "New invite link" })).toBeNull();
});

test("creating, resetting and revoking an invite replaces then clears its shareable URL", async () => {
  languagePreference.set("zh-CN");
  onTestFinished(() => languagePreference.set("system"));
  const request = settings("owner");
  const user = userEvent.setup();
  await user.click(await screen.findByRole("tab", { name: /Invites/ }));
  await user.click(await screen.findByRole("button", { name: "New invite link" }));
  const form = within(await screen.findByRole("dialog"));
  expect(form.queryByRole("radio", { name: "Never expires" })).toBeNull();
  expect(form.getByRole("radio", { name: "1 day" })).toBeEnabled();
  expect(form.getByRole("radio", { name: "3 days" })).toBeEnabled();
  expect(form.getByRole("radio", { name: "7 days" })).toBeChecked();
  expect(form.getByRole("button", { name: "Close" })).toBeEnabled();
  await user.type(form.getByRole("textbox", { name: "Name" }), "Workshop");
  await user.click(form.getByRole("radio", { name: "Limit uses" }));
  await fireEvent.input(form.getByRole("spinbutton"), { target: { value: "3" } });
  const before = Date.now();
  await user.click(form.getByRole("button", { name: "Create" }));
  expect(request).toHaveBeenCalledWith("/teams/t1/invites", {
    label: "Workshop",
    max_uses: 3,
    expires_at: expect.any(String),
  });
  const expires = Date.parse(
    String(
      request.mock.calls.find(([path, body]) => path.endsWith("/invites") && body)?.[1]?.expires_at,
    ),
  );
  expect(expires).toBeGreaterThanOrEqual(before + 7 * 86400000);
  expect(expires).toBeLessThanOrEqual(Date.now() + 7 * 86400000);
  await screen.findByText(location.origin + "/teams/join/first-abc");
  await user.click(screen.getByRole("button", { name: "Reset" }));
  await screen.findByText(location.origin + "/teams/join/next-xyz");
  expect(screen.queryByText(location.origin + "/teams/join/first-abc")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Copy" }));
  expect(await navigator.clipboard.readText()).toBe(location.origin + "/teams/join/next-xyz");
  await user.click(screen.getByRole("button", { name: "Revoke" }));
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Revoke" }),
  );
  await waitFor(() => expect(screen.queryByRole("button", { name: "Copy" })).toBeNull());
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.queryByRole("button", { name: "Reset" })).toBeNull();
});

test("enabled teams can select a permanent invite", async () => {
  const request = settings("owner", true);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("tab", { name: /Invites/ }));
  await user.click(await screen.findByRole("button", { name: "New invite link" }));
  const form = within(await screen.findByRole("dialog"));
  expect(form.getByRole("radio", { name: "7 days" })).toBeChecked();
  await user.click(form.getByRole("radio", { name: "Never expires" }));
  await user.type(form.getByRole("textbox", { name: "Name" }), "Permanent");
  await user.click(form.getByRole("button", { name: "Create" }));
  expect(request).toHaveBeenCalledWith("/teams/t1/invites", {
    label: "Permanent",
    max_uses: null,
    expires_at: null,
  });
});

function invitePreview(status: string, signInUrl?: string) {
  const cowork = vi.fn().mockResolvedValue({
    name: "Studio",
    member_count: 2,
    inviter: "Carol",
    status,
    already_member: status === "already_member",
    team_id: "t1",
  });
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({
    api: new CoworkApi(cowork),
    profile: async () => ({ displayName: "Alice" }),
  } as unknown as ReturnType<typeof coworkContext.useCowork>);
  vi.spyOn(hostContext, "useDashboardHost").mockReturnValue({
    listConfirmed: !signInUrl,
    signInUrl,
  } as hostContext.DashboardHost);
  render(InvitePreview, { code: "abc" });
  return cowork;
}

test("an existing member can enter the team directly from the invite preview", async () => {
  const cowork = invitePreview("already_member");
  await fireEvent.click(await screen.findByRole("button", { name: "Open team" }));
  expect(goto).toHaveBeenCalledWith("/teams/t1");
  expect(cowork).toHaveBeenCalledTimes(1);
});

test("signed-out visitors can sign in from a valid invite", async () => {
  invitePreview("active", "/login");
  expect(await screen.findByRole("button", { name: "Sign in and join" })).toBeEnabled();
});

test.each(["invalid", "expired", "exhausted", "revoked"])(
  "%s invites offer no join action",
  async (status) => {
    invitePreview(status);
    expect(await screen.findByRole("link", { name: "Back to Pontia" })).toHaveAttribute(
      "href",
      "/",
    );
    expect(screen.queryByRole("button", { name: /Join|Open team/ })).toBeNull();
  },
);

test("a full team disables joining from the invite preview", async () => {
  invitePreview("team_full");
  expect(await screen.findByRole("button", { name: "Join team" })).toBeDisabled();
});

test("joining is disabled when the last place is taken after preview", async () => {
  const cowork = invitePreview("active");
  const button = await screen.findByRole("button", { name: "Join team" });
  cowork.mockRejectedValueOnce(new coworkContext.CoworkError(409, "team_full"));
  await userEvent.click(button);
  expect(await screen.findByRole("status")).toBeVisible();
  expect(button).toBeDisabled();
});

test("removed members cannot join from the invite preview", async () => {
  invitePreview("removed");
  expect(await screen.findByRole("button", { name: "Join team" })).toBeDisabled();
  expect(screen.getByRole("alert")).toBeVisible();
});

test("removal after preview disables further join attempts", async () => {
  const cowork = invitePreview("active");
  const join = await screen.findByRole("button", { name: "Join team" });
  cowork.mockRejectedValueOnce(new coworkContext.CoworkError(403, "member_removed"));
  await fireEvent.click(join);
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.getByRole("button", { name: "Join team" })).toBeDisabled();
});
