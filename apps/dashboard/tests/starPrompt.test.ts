import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import * as star from "$lib/githubStar.svelte";
import * as host from "../src/device/hostContext";
import * as cowork from "../src/features/cowork/context";
import StarPrompt from "../src/components/layout/StarPrompt.svelte";

function show(mode: host.DashboardHost["mode"], enabled = false) {
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    mode,
    activeDevice: { state: "online" },
  } as host.DashboardHost);
  vi.spyOn(cowork, "tryUseCowork").mockReturnValue(
    mode === "local" ? null : ({ enabled } as ReturnType<typeof cowork.useCowork>),
  );
  localStorage.setItem(
    "pontia.githubStar",
    JSON.stringify({
      state: "eligible",
      sends: 10,
      days: ["1", "2", "3"],
      shownDays: [],
    }),
  );
  const state = new star.StarPromptState();
  vi.spyOn(star, "githubStar", "get").mockReturnValue(state);
  render(StarPrompt);
}

afterEach(() => vi.restoreAllMocks());

test("the local invite opens a new tab and leaves the Star prompt available", async () => {
  show("local");
  const invite = await screen.findByRole("link", { name: /Pontia Dev Team/ });
  expect(invite).toHaveAttribute("href", "https://app.pontia.dev/teams/join/YDMyARkK5B");
  expect(invite).toHaveAttribute("target", "_blank");
  const progress = localStorage.getItem("pontia.githubStar");
  await fireEvent.click(invite);
  expect(localStorage.getItem("pontia.githubStar")).toBe(progress);
  await fireEvent.click(screen.getByRole("button", { name: "Don't show again" }));
  expect(screen.queryByRole("region")).toBeNull();
});

test("the public invite stays in-app after starring", async () => {
  show("public", true);
  await fireEvent.click(await screen.findByRole("link", { name: "Star on GitHub" }));
  expect(screen.queryByRole("link", { name: "Star on GitHub" })).toBeNull();
  const invite = screen.getByRole("link", { name: /Pontia Dev Team/ });
  expect(invite).toHaveAttribute("href", "/teams/join/YDMyARkK5B");
  expect(invite).not.toHaveAttribute("target");
});

test("the public prompt offers only the Star action when Team is disabled", async () => {
  show("public");
  await screen.findByRole("link", { name: "Star on GitHub" });
  expect(screen.queryByRole("link", { name: /Pontia Dev Team/ })).toBeNull();
});
