import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import * as star from "$lib/githubStar.svelte";
import * as host from "../src/device/hostContext";
import StarPrompt from "../src/components/layout/StarPrompt.svelte";

function show(mode: host.DashboardHost["mode"]) {
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    mode,
    activeDevice: { state: "online" },
  } as host.DashboardHost);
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

test("dismisses the local Star prompt", async () => {
  show("local");
  await screen.findByRole("link", { name: "Star on GitHub" });
  await fireEvent.click(screen.getByRole("button", { name: "Don't show again" }));
  expect(screen.queryByRole("region")).toBeNull();
});

test("hides the public Star action after starring", async () => {
  show("public");
  await fireEvent.click(await screen.findByRole("link", { name: "Star on GitHub" }));
  expect(screen.queryByRole("link", { name: "Star on GitHub" })).toBeNull();
});
