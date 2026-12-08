import { page } from "$app/state";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { navigate } from "$lib/navigation";
import BotTopicColumn from "../../src/components/bots/BotTopicColumn.svelte";
import { testDevice } from "../deviceFixture";

vi.mock("../../src/features/bots/topicColumn.svelte", () => ({
  useTopicColumn: () => ({ setDetached: vi.fn() }),
}));
vi.mock("$lib/navigation", async (importOriginal) => ({
  ...(await importOriginal()),
  navigate: vi.fn(),
}));

beforeEach(() => {
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([]);
});
afterEach(() => vi.restoreAllMocks());

test("disables topic creation when the route has no Bot", () => {
  render(BotTopicColumn);
  expect(screen.getByRole("button", { name: "Create topic" })).toBeDisabled();
});

test("creates a topic for the route Bot and opens it within the current device", async () => {
  vi.spyOn(page, "params", "get").mockReturnValue({ handle: "work", botId: "design" });
  const create = vi.spyOn(testDevice.api, "createBotTopic").mockResolvedValue({
    topic: {
      id: "review",
      title: "Design review",
      bot_id: "design",
      color: "blue",
      status: "open",
      work_status: { kind: "idle" },
      pinned: false,
      archived_at: null,
      created_at: "2026-05-14T00:00:00Z",
      last_activity_at: "2026-05-14T00:00:00Z",
      message_count: 0,
      reply_count: 0,
      open_todo_count: 0,
      no_reply_message_id: null,
      root_message_id: null,
      root_summary: null,
      latest_reply: null,
    },
    imported_count: 0,
  });
  render(BotTopicColumn, { handle: "work" });
  await fireEvent.click(screen.getByRole("button", { name: "Create topic" }));
  const dialog = within(await screen.findByRole("dialog", { name: "New topic" }));
  await fireEvent.input(dialog.getByRole("textbox", { name: "Topic title" }), {
    target: { value: "Design review" },
  });
  await fireEvent.click(dialog.getByRole("button", { name: "Create and open" }));
  await waitFor(() =>
    expect(navigate).toHaveBeenCalledWith(
      "/bots/design",
      { topic: "review" },
      {
        scope: "/work",
        preserveSidePanel: true,
      },
    ),
  );
  expect(create).toHaveBeenCalledWith("design", { title: "Design review" });
});
