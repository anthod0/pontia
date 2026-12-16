import { toast } from "svelte-sonner";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import * as navigation from "$lib/navigation";
import * as clipboard from "$lib/copyText";
import DesktopMessagesPage from "../src/views/desktop/DesktopMessagesPage.svelte";
import type { Bot, BotMessage } from "../src/api/types";
import { testDevice } from "./deviceFixture";

afterEach(() => vi.restoreAllMocks());

function renderDirectory(attachments = false) {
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
          content:
            bot.name +
            " release notes" +
            (attachments
              ? "\n\n```attachments\n/work/notes.md\n/work/chart.png\n/work/app.ts\n```"
              : ""),
          status: "normal",
          created_at: "2026-12-01T08:00:00Z",
          bookmarked_at: "2026-12-02T08:00:00Z",
        },
      ],
    ]),
  );
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue(bots);
  vi.spyOn(testDevice.api, "getBotTodos").mockImplementation(async (id) => ({
    open: attachments ? saved.get(id)! : [],
    recently_resolved: [],
  }));
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async (id) => ({
    bot: bots.find((bot) => bot.bot_id === id)!,
    entries: [],
    status: { kind: "idle" },
    generation_notice: null,
    notice_session_id: null,
    file_link_session: { session_id: id + "-session", workspace: "/work" },
    next_before: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
  }));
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
  await userEvent.click(row.getByText("Show less"));
  expect(trigger).toHaveFocus();
  const remove = within(atlas).getByRole("button", { name: "Remove bookmark" });
  expect(remove).toHaveTextContent("Remove bookmark");
  expect(remove.previousElementSibling).toHaveAccessibleName("More actions");
  await fireEvent.click(remove);
  await waitFor(() => expect(screen.queryByText("Atlas release notes")).toBeNull());
  expect(screen.getByText("Lumen release notes")).toBeVisible();
});

test.each(["Todos", "Bookmarks"])(
  "%s preview attachments without opening the message",
  async (tab) => {
    const navigate = vi.spyOn(navigation, "navigate");
    const content = vi
      .spyOn(testDevice.fileApi, "pathFileContent")
      .mockResolvedValue(new Response("# Release plan"));
    const image = vi.spyOn(testDevice.previews, "imageUrl").mockResolvedValue("blob:chart");
    renderDirectory(true);
    if (tab === "Bookmarks")
      await userEvent.click(await screen.findByRole("tab", { name: /Bookmarks/ }));
    const row = within(
      (await screen.findByRole("button", { name: /Lumen release notes/ })).closest("article")!,
    );
    const header = row.getByRole("button", { name: /Lumen release notes/ });
    if (tab === "Todos") {
      await userEvent.click(await row.findByRole("button", { name: "Preview notes.md" }));
      expect(await screen.findByRole("heading", { name: "Release plan" })).toBeVisible();
      expect(content).toHaveBeenCalledWith(
        "Lumen-session",
        "/work/notes.md",
        expect.any(AbortSignal),
      );
    } else {
      (await row.findByRole("button", { name: "Preview chart.png" })).focus();
      await userEvent.keyboard("{Enter}");
      expect(await screen.findByRole("dialog")).toBeVisible();
      expect(image).toHaveBeenCalledWith("Lumen-session", "/work/chart.png");
    }
    expect(header).toHaveAttribute("aria-expanded", "false");
    expect(navigate).not.toHaveBeenCalled();
  },
);

test("attachment overflow reveals the remaining files for preview", async () => {
  vi.spyOn(testDevice.fileApi, "pathFileContent").mockResolvedValue(
    new Response("export const count = 3"),
  );
  renderDirectory(true);
  const header = await screen.findByRole("button", { name: /Atlas release notes/ });
  const row = within(header.closest("article")!);
  await userEvent.click(row.getByRole("button", { name: "+1" }));
  await userEvent.click(await row.findByRole("button", { name: "Preview app.ts" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByTitle("/work/app.ts")).toBeVisible();
  expect(header).toHaveAttribute("aria-expanded", "true");
});
