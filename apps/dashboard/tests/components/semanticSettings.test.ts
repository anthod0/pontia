import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import SemanticSettingsSection from "../../src/components/settings/SemanticSettingsSection.svelte";
import type { SemanticStatus } from "../../src/api/types";
import { testDevice as device } from "../deviceFixture";

const off: SemanticStatus = {
  enabled: false,
  assets: { state: "disabled", downloaded_bytes: 0, total_bytes: 0 },
  has_data: false,
  indexed: 0,
  unindexed: 10,
  backfill: { status: "idle", processed: 0, total: 0 },
  last_error: null,
};
const ready: SemanticStatus = {
  ...off,
  enabled: true,
  has_data: true,
  assets: { ...off.assets, state: "ready" },
};

afterEach(() => {
  vi.unstubAllGlobals();
  device.queryClient.clear();
});

function setup(initial: SemanticStatus) {
  let status = initial;
  const writes = vi.fn();
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    if (path === "/api/v1/memories/semantic/status") return Response.json(status);
    const body = init.body ? JSON.parse(String(init.body)) : undefined;
    writes(init.method, path, body);
    if (path === "/api/v1/system/settings") {
      status = ready;
      return Response.json({ cowork: { enabled: false }, ...body });
    }
    if (path === "/api/v1/memories/semantic/purge") status = off;
    if (path === "/api/v1/memories/semantic/backfill") {
      status = {
        ...ready,
        backfill: {
          status:
            body.action === "cancel" ? "idle" : body.action === "pause" ? "paused" : "running",
          processed: 3,
          total: 10,
        },
      };
    }
    return Response.json(status);
  });
  render(SemanticSettingsSection, { device, online: true });
  return {
    writes,
    async changed(next: SemanticStatus) {
      status = next;
      await device.invalidation.invalidateQueriesForDashboardEvent({
        kind: "memory_semantic_changed",
      });
    },
  };
}

test("enables semantic search only on request and refreshes download progress from device events", async () => {
  const { writes, changed } = setup(off);
  await screen.findByText("Off");
  expect(screen.queryByRole("button", { name: "Remove model and vectors" })).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.getByRole("link")).toHaveAttribute("href", "https://ai.google.dev/gemma/terms");
  expect(writes).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("switch"));
  await screen.findByText("Ready");
  expect(writes).toHaveBeenCalledExactlyOnceWith("PATCH", "/api/v1/system/settings", {
    semantic_search: { enabled: true },
  });
  await changed({
    ...ready,
    assets: { state: "downloading", downloaded_bytes: 100, total_bytes: 250 },
  });
  expect(await screen.findByText(/Downloading 40%/)).toBeVisible();
  await changed({
    ...ready,
    assets: { ...off.assets, state: "failed" },
    last_error: "Download interrupted",
  });
  expect(await screen.findByText("Download interrupted")).toBeVisible();
  expect(screen.getByRole("button", { name: "Retry" })).toBeEnabled();
});

test("controls backfill and displays processed memories", async () => {
  const { writes } = setup(ready);
  for (const [label, action] of [
    ["Index existing memories", "start"],
    ["Pause", "pause"],
    ["Resume", "resume"],
    ["Cancel", "cancel"],
  ]) {
    const button = await screen.findByRole("button", { name: label });
    await waitFor(() => expect(button).toBeEnabled());
    await fireEvent.click(button);
    expect(writes).toHaveBeenLastCalledWith("POST", "/api/v1/memories/semantic/backfill", {
      action,
    });
    if (action !== "cancel") expect(await screen.findByText("3 / 10")).toBeVisible();
  }
  await waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull());
});

test("requires confirmation to purge retained vectors while disabled", async () => {
  const { writes } = setup({ ...off, has_data: true });
  const name = "Remove model and vectors";
  await fireEvent.click(await screen.findByRole("button", { name }));
  const dialog = await screen.findByRole("alertdialog");
  expect(writes).not.toHaveBeenCalled();
  await fireEvent.click(within(dialog).getByRole("button", { name }));
  expect(writes).toHaveBeenCalledExactlyOnceWith(
    "POST",
    "/api/v1/memories/semantic/purge",
    undefined,
  );
  await waitFor(() => expect(screen.queryByRole("button", { name })).toBeNull());
});
