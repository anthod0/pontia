import { toast } from "svelte-sonner";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import * as clipboard from "$lib/copyText";
import DesktopMessagesPage from "../src/views/desktop/DesktopMessagesPage.svelte";
import type { Bot, BotMessage } from "../src/api/types";
import { testDevice } from "./deviceFixture";

afterEach(() => vi.restoreAllMocks());

function renderDirectory() {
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
}

test("closes the reply sheet without a success toast after sending", async () => {
  const success = vi.spyOn(toast, "success").mockReturnValue("sent");
  const send = vi.spyOn(testDevice.api, "sendBotMessage").mockResolvedValue({
    id: "new",
    kind: "user_input",
    content: "Thanks",
    status: "normal",
    created_at: "2026-12-03T08:00:00Z",
  });
  renderDirectory();
  await userEvent.click(await screen.findByRole("tab", { name: /Bookmarks/ }));
  const atlas = (await screen.findByText("Atlas release notes")).closest("article")!;
  await userEvent.click(within(atlas).getByRole("button", { name: "Reply" }));
  const reply = within(await screen.findByRole("dialog", { name: "Reply" }));
  const input = reply.getByRole("textbox");
  await fireEvent.input(input, { target: { value: "Thanks" } });
  await fireEvent.click(reply.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(input).not.toBeInTheDocument());
  expect(send).toHaveBeenCalledOnce();
  expect(success).not.toHaveBeenCalled();
});

test("removing a bookmark from one Bot preserves the other Bot's bookmark", async () => {
  renderDirectory();
  await userEvent.click(await screen.findByRole("tab", { name: /Bookmarks/ }));
  const atlas = (await screen.findByText("Atlas release notes")).closest("article")!;
  atlas.scrollIntoView = vi.fn();
  const row = within(atlas);
  const trigger = row.getByRole("button", { name: /Atlas release notes/, expanded: false });
  const copy = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  trigger.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.click(await row.findByText("Atlas release notes"));
  expect(trigger).toHaveAttribute("aria-expanded", "true");
  await userEvent.click(row.getByRole("button", { name: "Copy" }));
  expect(copy).toHaveBeenCalledWith("Atlas release notes");
  expect(row.getByRole("button", { name: "Context" })).toBeVisible();
  await userEvent.click(row.getByRole("button", { name: "Show less" }));
  expect(trigger).toHaveFocus();
  const remove = within(atlas).getByRole("button", { name: "Remove bookmark" });
  expect(remove).toHaveTextContent("Remove bookmark");
  expect(remove.previousElementSibling).toHaveAccessibleName("More actions");
  await fireEvent.click(remove);
  await waitFor(() => expect(screen.queryByText("Atlas release notes")).toBeNull());
  expect(screen.getByText("Lumen release notes")).toBeVisible();
});
