import { render, screen, waitFor } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { page } from "$app/state";
import TeamLayout from "../../src/routes/teams/[team]/+layout.svelte";
import * as cowork from "../../src/features/cowork/context";
import * as host from "../../src/device/hostContext";
import { CoworkApi } from "../../src/features/cowork/api";
import { createSummaryStore } from "../../src/features/cowork/summaryStore.svelte";

vi.mock("$app/state", async () => {
  const { SvelteURL } = await import("svelte/reactivity");
  const url = new SvelteURL("http://localhost/teams/studio");
  return {
    page: {
      url,
      state: {},
      get params() {
        return { team: "studio", channel: url.pathname.split("/")[4] };
      },
      get route() {
        return { id: url.pathname.includes("/c/") ? "/teams/[team]/c/[channel]" : "/teams/[team]" };
      },
    },
  };
});
vi.mock("$app/navigation", async (original) => ({
  ...(await original<typeof import("$app/navigation")>()),
  goto: (to: string) => {
    page.url.pathname = to;
  },
}));

test("the team layout keeps its socket and initial feed across the default redirect and channel navigation", async () => {
  const team = { id: "one", slug: "studio", name: "Studio", role: "member", member_count: 1 };
  const channels = ["first", "second"].map((id, i) => ({
    id,
    kind: "forum",
    name: id,
    is_default: Number(!i),
  }));
  const initial = { channel_id: "first", topics: [], next_cursor: null };
  const request = vi.fn().mockImplementation(async (path: string) => {
    if (path === "/inbox/summary") return { teams: [team] };
    if (path === "/teams/one/snapshot")
      return {
        team,
        channels,
        members: [],
        bots: [],
        recent_topics: [],
        online_user_ids: [],
        initial_feed: initial,
        sync_seq: 1,
      };
    if (path === "/teams/one/channels/second/topics?status=open")
      return { topics: [], next_cursor: null };
    throw Error(path);
  });
  const api = new CoworkApi(request);
  const summary = createSummaryStore(api);
  const close = vi.fn();
  const connectTeamWs = vi.fn(() => ({ close }));
  vi.spyOn(cowork, "useCowork").mockReturnValue({
    api,
    summary,
    connectTeamWs,
  } as unknown as ReturnType<typeof cowork.useCowork>);
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    devices: [],
  } as unknown as host.DashboardHost);
  await summary.refresh();
  const view = render(TeamLayout, {
    children: createRawSnippet(() => ({ render: () => "<span></span>" })),
  });
  await waitFor(() => expect(page.url.pathname).toBe("/teams/studio/c/first"));
  expect(await screen.findByRole("heading", { name: "first" })).toBeVisible();
  page.url.pathname = "/teams/studio/c/second";
  expect(await screen.findByRole("heading", { name: "second" })).toBeVisible();
  expect(request.mock.calls.map(([path]) => path)).toEqual([
    "/inbox/summary",
    "/teams/one/snapshot",
    "/teams/one/channels/second/topics?status=open",
  ]);
  expect(connectTeamWs).toHaveBeenCalledOnce();
  expect(close).not.toHaveBeenCalled();
  view.unmount();
  expect(close).toHaveBeenCalledOnce();
});
