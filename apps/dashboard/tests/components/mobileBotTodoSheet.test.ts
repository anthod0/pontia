import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { BotChatController } from "../../src/features/bots/botChat.svelte";
import MobileBotTodoSheet from "../../src/views/mobile/bots/MobileBotTodoSheet.svelte";
import { testDevice } from "../deviceFixture";

test("the sticky message tabs cover the area behind the sheet close button", async () => {
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({ open: [], recently_resolved: [] });
  vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue([]);
  const chat = {
    timeline: { bot: { bot_id: "atlas" } },
    view: { topic: null },
  } as BotChatController;
  render(MobileBotTodoSheet, {
    props: { open: true, list: "todo", chat, oncontext: vi.fn(), onjump: vi.fn() },
  });

  const tabs = await screen.findByRole("tablist");
  expect(tabs.parentElement).toHaveClass("sticky", "bg-popover", "pr-12");
  expect(tabs.closest('[data-slot="tabs"]')).toHaveClass("isolate");
  await fireEvent.click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});
