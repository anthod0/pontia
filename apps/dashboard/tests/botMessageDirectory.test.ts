import { toast } from "svelte-sonner";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import * as clipboard from "$lib/copyText";
import DesktopMessagesPage from "../src/views/desktop/DesktopMessagesPage.svelte";
import type { Bot, BotMessage } from "../src/api/types";
import { testDevice } from "./deviceFixture";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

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
              ? "\n\n```attachments\n/work/notes.md\n/work/chart.png\n/work/app.ts\n/work/plan.png\n```"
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
  "%s open inline images in the viewer and leave other files as labels",
  async (tab) => {
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
        observe() {
          this.callback([{ isIntersecting: true }]);
        }
        disconnect() {}
      },
    );
    vi.spyOn(testDevice.fileApi, "pathFileInfo").mockResolvedValue({
      media_type: "image/png",
      size: 100,
      etag: null,
    });
    vi.spyOn(testDevice.previews, "imageUrl").mockImplementation(
      async (session, path) => `blob:${session}${path}`,
    );
    renderDirectory(true);
    if (tab === "Bookmarks")
      await userEvent.click(await screen.findByRole("tab", { name: /Bookmarks/ }));
    const header = await screen.findByRole("button", { name: /Lumen release notes/ });
    const row = within(header.closest("article")!);
    expect(await row.findByRole("img", { name: "chart.png" })).toHaveAttribute(
      "src",
      "blob:Lumen-session/work/chart.png",
    );
    expect(header).toHaveAttribute("aria-expanded", "false");
    expect(row.getByText("notes.md").closest("button,a")).toBeNull();
    expect(row.getByText("app.ts").closest("button,a")).toBeNull();

    const bubble = vi.fn();
    header.closest("article")!.addEventListener("click", bubble);
    const thumbnail = row.getByRole("button", { name: "Enlarge plan.png" });
    await userEvent.click(thumbnail);
    const viewer = within(await screen.findByRole("dialog"));
    expect(viewer.getByRole("heading", { name: "plan.png", hidden: true })).toBeInTheDocument();
    expect(viewer.getByRole("button", { name: "Next image" })).toBeDisabled();
    await userEvent.click(viewer.getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    thumbnail.focus();
    await userEvent.keyboard(tab === "Todos" ? "{Enter}" : " ");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(bubble).not.toHaveBeenCalled();
    expect(header).toHaveAttribute("aria-expanded", "false");
  },
);
