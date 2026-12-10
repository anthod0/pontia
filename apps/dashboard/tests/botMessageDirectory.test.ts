import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import DesktopMessagesPage from "../src/views/desktop/DesktopMessagesPage.svelte";
import type { Bot, BotMessage } from "../src/api/types";
import { testDevice } from "./deviceFixture";

afterEach(() => vi.restoreAllMocks());

test("removing a bookmark from one Bot preserves the other Bot's bookmark", async () => {
  const bots: Bot[] = ["Atlas", "Lumen"].map((name) => ({
    name,
    bot_id: name,
    description: null,
    avatar_shape: "classic",
    avatar_color: "blue",
    client_type: "pi",
    client_key: "default",
    model: "test",
    reasoning_effort: null,
  }));
  const saved = new Map<string, BotMessage[]>(
    bots.map((bot) => [
      bot.bot_id,
      [
        {
          id: "saved",
          kind: "bot_reply",
          content: bot.name + " release notes",
          status: "normal",
          created_at: "2026-12-01T08:00:00Z",
          bookmarked_at: "2026-12-02T08:00:00Z",
        },
      ],
    ]),
  );
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue(bots);
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({ open: [], recently_resolved: [] });
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(() => new Promise(() => {}));
  vi.spyOn(testDevice.api, "getBotBookmarks").mockImplementation(async (id) => saved.get(id)!);
  vi.spyOn(testDevice.api, "setBotBookmark").mockImplementation(async (botId, id) => {
    const items = saved.get(botId)!;
    const message = items.find((item) => item.id === id)!;
    saved.set(
      botId,
      items.filter((item) => item.id !== id),
    );
    return { ...message, bookmarked_at: null };
  });

  render(DesktopMessagesPage);
  await userEvent.click(await screen.findByRole("tab", { name: /Bookmarks/ }));
  const atlas = (await screen.findByText("Atlas release notes")).closest("li")!;
  await fireEvent.click(within(atlas).getByRole("button", { name: "Remove bookmark" }));
  await waitFor(() => expect(screen.queryByText("Atlas release notes")).toBeNull());
  expect(screen.getByText("Lumen release notes")).toBeVisible();
});
