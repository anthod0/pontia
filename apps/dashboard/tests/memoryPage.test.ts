import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "svelte-sonner";
import Toaster from "../src/lib/components/ui/sonner/sonner.svelte";
import MemoryPage from "../src/pages/MemoryPage.svelte";
import { token } from "../src/stores/auth";
import { createEmptyData, createSampleData } from "../mock/data";
import { createMockDevice, handleDeviceRequest, type MockDevice } from "../mock/server";
import { testDevice } from "./deviceFixture";

let device: MockDevice;
function serve(data = createSampleData()) {
  device = createMockDevice(data);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const request = new Request(new URL(String(input), "http://localhost"), init);
      return handleDeviceRequest(
        device,
        request,
        new URL(request.url).pathname.replace("/api/v1", ""),
      );
    }),
  );
}
beforeEach(() => {
  token.set("test-token");
  testDevice.queryClient.clear();
  serve();
});
afterEach(() => {
  toast.dismiss();
  vi.unstubAllGlobals();
});

test("lists active memories newest first and searches their text", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  const list = await screen.findByRole("list", { name: "Memories" });
  const items = within(list).getAllByRole("listitem");
  const active = device.data.memory.memories.filter((memory) => !memory.archived);
  expect(items).toHaveLength(active.length);
  expect(screen.getByText(`${active.length} memories`)).toBeInTheDocument();
  expect(items[0]).toHaveTextContent("Codex");
  expect(within(list).queryByText(/只保存在当前浏览器中/)).toBeNull();

  await user.type(screen.getByRole("textbox", { name: "Search memories" }), "cloudflare");
  expect(await screen.findByText("2 matching memories")).toBeInTheDocument();
  expect(
    within(screen.getByRole("list", { name: "Memories" })).getAllByRole("listitem"),
  ).toHaveLength(2);

  await user.clear(screen.getByRole("textbox", { name: "Search memories" }));
  await user.type(screen.getByRole("textbox", { name: "Search memories" }), "no such words");
  expect(await screen.findByText("No matching memories")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Clear search" }));
  expect(await screen.findByText(`${active.length} memories`)).toBeInTheDocument();
});

test("shows USER.md in the About you tab", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(screen.getByRole("tab", { name: "About you" }));
  expect(await screen.findByText("USER.md")).toBeInTheDocument();
  await user.click(screen.getByRole("radio", { name: "Source" }));
  expect(screen.getByText(/称呼：安东/)).toBeInTheDocument();
});

test("explains where memories and USER.md come from on a new device", async () => {
  serve(createEmptyData());
  const user = userEvent.setup();
  render(MemoryPage);
  expect(await screen.findByText("Memories appear here")).toBeInTheDocument();
  expect(screen.queryByRole("textbox", { name: "Search memories" })).toBeNull();
  await user.click(screen.getByRole("tab", { name: "About you" }));
  expect(await screen.findByText("Bots fill this in as they learn about you")).toBeInTheDocument();
});

test("edits USER.md and keeps a stale draft from overwriting a Bot's change", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(screen.getByRole("tab", { name: "About you" }));
  await user.click(await screen.findByRole("button", { name: "Edit" }));
  const editor = screen.getByRole("textbox", { name: "USER.md contents" });
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  await user.clear(editor);
  await user.type(editor, "称呼：小林");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("称呼：小林")).toBeInTheDocument();
  expect(device.data.memory.user.text).toBe("称呼：小林");

  await user.click(screen.getByRole("button", { name: "Edit" }));
  device.data.memory.user = { text: "称呼：林（Bot 改的）", updated_at: new Date().toISOString() };
  await user.type(screen.getByRole("textbox", { name: "USER.md contents" }), "\n语言：中文");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText(/A Bot changed USER.md/)).toBeInTheDocument();
  expect(device.data.memory.user.text).toBe("称呼：林（Bot 改的）");
  const startOver = screen.getByRole("button", { name: "Edit the latest version" });
  await waitFor(() => expect(startOver).toBeEnabled());
  await user.click(startOver);
  expect(screen.getByRole("textbox", { name: "USER.md contents" })).toHaveValue(
    "称呼：林（Bot 改的）",
  );
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByText("称呼：林（Bot 改的）")).toBeInTheDocument();
});

test("blocks saves over the character limit", async () => {
  serve(createEmptyData());
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(screen.getByRole("tab", { name: "About you" }));
  await user.click(await screen.findByRole("button", { name: "Write it yourself" }));
  const editor = screen.getByRole("textbox", { name: "USER.md contents" });
  await user.click(editor);
  await user.paste("字".repeat(2001));
  expect(editor).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByText("2,001 / 2,000 characters")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
});

test("shows labels for the active node and its topic on hover and selection", async () => {
  using _width = vi.spyOn(Element.prototype, "clientWidth", "get").mockReturnValue(1320);
  using _height = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(880);
  const [memory, neighbor, isolated] = device.data.memory.memories;
  device.data.memory.memories = [memory, neighbor, isolated];
  device.data.memory.edges = [{ memory_a_id: memory.id, memory_b_id: neighbor.id }];
  memory.keywords = neighbor.keywords = ["Shared topic"];
  isolated.keywords = ["Other topic"];
  memory.content = "Focus memory";
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(await screen.findByRole("radio", { name: "Graph" }));
  const graph = within(await screen.findByRole("group", { name: "Graph" }));
  const node = graph.getByRole("button", { name: memory.content });
  function expectLabels(active: boolean) {
    expect(!!graph.queryByText(memory.content)).toBe(active);
    expect(!!graph.queryByText("Shared topic")).toBe(active);
    expect(graph.queryByText("Other topic")).toBeNull();
  }
  expectLabels(false);
  await user.hover(node);
  expectLabels(true);
  await user.unhover(node);
  expectLabels(false);
  node.focus();
  await user.keyboard("{Enter}");
  expectLabels(true);
  await user.click(screen.getByRole("button", { name: "Close" }));
  expectLabels(false);
});

test("navigates connected memories, returns, and saves an edit visible in the list", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(await screen.findByRole("radio", { name: "Graph" }));
  const [first, second] = device.data.memory.memories;
  const node = await screen.findByRole("button", { name: first.content, exact: true });
  node.focus();
  await user.keyboard("{Enter}");
  const panel = await screen.findByRole("complementary", { name: "View details" });
  await user.click(
    within(panel).getByRole("button", { name: new RegExp(second.content.slice(0, 12)) }),
  );
  await user.click(within(panel).getByRole("button", { name: first.content, exact: true }));
  await user.click(within(panel).getByRole("button", { name: "Edit" }));
  const content = within(panel).getByRole("textbox", { name: "Content" });
  await user.clear(content);
  await user.type(content, "A revised decision");
  await user.click(within(panel).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(device.data.memory.memories[0].content).toBe("A revised decision"));
  await user.click(screen.getByRole("radio", { name: "List" }));
  expect(
    await within(screen.getByRole("list", { name: "Memories" })).findByText("A revised decision"),
  ).toBeInTheDocument();
});

test("adds and removes a connection from the selected memory", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(await screen.findByRole("radio", { name: "Graph" }));
  const [origin, , , target] = device.data.memory.memories;
  (await screen.findByRole("button", { name: origin.content })).focus();
  await user.keyboard("{Enter}");
  const panel = await screen.findByRole("complementary", { name: "View details" });
  await user.click(within(panel).getByRole("button", { name: "Link", exact: true }));
  await user.type(await screen.findByPlaceholderText("Search memories to link"), "0.8.5");
  await user.click(screen.getByText(target.content, { selector: "button span" }));
  const linked = await within(panel).findByRole("button", { name: new RegExp("发布 Pontia") });
  const row = linked.closest("li")!;
  await user.click(within(row).getByRole("button", { name: "Unlink" }));
  await waitFor(() =>
    expect(within(panel).queryByRole("button", { name: new RegExp("发布 Pontia") })).toBeNull(),
  );
});

test("expands a list entry, saves its content and keywords, and collapses it with the keyboard", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  const memory = device.data.memory.memories[0];
  const row = await screen.findByRole("button", {
    name: new RegExp(memory.content.slice(0, 12)),
    expanded: false,
  });
  row.focus();
  await user.keyboard("{Enter}");
  await user.click(screen.getByRole("button", { name: "Edit" }));
  const content = screen.getByRole("textbox", { name: "Content" });
  await user.clear(content);
  await user.type(content, "First line{Enter}Second line");
  const keywords = screen.getByRole("textbox", { name: /Keywords/ });
  await user.clear(keywords);
  await user.type(keywords, "one， two");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(memory).toMatchObject({ content: "First line\nSecond line", keywords: ["one", "two"] }),
  );
  expect(await screen.findByText("two")).toBeVisible();
  expect(row).toHaveAttribute("aria-expanded", "true");
  row.focus();
  await user.keyboard(" ");
  expect(row).toHaveAttribute("aria-expanded", "false");
});

test("archives an expanded list entry and restores it with Undo", async () => {
  const user = userEvent.setup();
  render(Toaster);
  render(MemoryPage);
  const memory = device.data.memory.memories[0];
  const name = new RegExp(memory.content.slice(0, 12));
  await user.click(await screen.findByRole("button", { name }));
  screen.getByRole("button", { name: "More actions" }).focus();
  await user.keyboard("{Enter}");
  await user.click(await screen.findByText("Archive", { selector: '[role="menuitem"]' }));
  await waitFor(() => expect(memory.archived).toBe(true));
  expect(screen.queryByRole("button", { name })).toBeNull();
  const notice = (await screen.findByText("Archived")).closest('[role="status"]') as HTMLElement;
  within(notice).getByRole("button", { name: "Undo" }).focus();
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("button", { name, expanded: false })).toBeVisible();
});

test("travels to an older connection and returns to recent memories", async () => {
  const user = userEvent.setup();
  const [recent, older] = device.data.memory.memories;
  older.occurred_at = new Date(Date.now() - 180 * 86_400_000).toISOString();
  render(MemoryPage);
  await user.click(await screen.findByRole("radio", { name: "Graph" }));
  const graph = await screen.findByRole("group", { name: "Graph" });
  await user.click(screen.getByRole("radio", { name: "7 days" }));
  expect(within(graph).queryByRole("button", { name: older.content })).toBeNull();
  (await within(graph).findByRole("button", { name: recent.content })).focus();
  await user.keyboard("{Enter}");
  const panel = await screen.findByRole("complementary", { name: "View details" });
  await user.click(
    within(panel).getByRole("button", { name: new RegExp(older.content.slice(0, 12)) }),
  );
  expect(within(graph).getByRole("button", { name: older.content })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(within(graph).queryByRole("button", { name: recent.content })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Today", exact: true }));
  expect(within(graph).getByRole("button", { name: recent.content })).toBeInTheDocument();
});

test("switches the graph and time focus to the selected window", async () => {
  const [recent, older] = device.data.memory.memories;
  const now = Date.now();
  recent.occurred_at = new Date(now - 12 * 3_600_000).toISOString();
  older.occurred_at = new Date(now - 5 * 86_400_000).toISOString();
  const user = userEvent.setup();
  render(MemoryPage);
  await user.click(await screen.findByRole("radio", { name: "Graph" }));
  const graph = within(await screen.findByRole("group", { name: "Graph" }));
  await user.click(screen.getByRole("radio", { name: "24 hours" }));
  const slider = screen.getByRole<HTMLInputElement>("slider", { name: "Time focus" });
  expect(Number(slider.max) - Number(slider.min)).toBe(86_400_000);
  expect(graph.getByRole("button", { name: recent.content })).toBeInTheDocument();
  expect(graph.queryByRole("button", { name: older.content })).toBeNull();
  await user.click(screen.getByRole("radio", { name: "7 days" }));
  expect(Number(slider.max) - Number(slider.min)).toBe(7 * 86_400_000);
  expect(graph.getByRole("button", { name: older.content })).toBeInTheDocument();
});

test("creates a user memory on a new device and reports a full user memory list", async () => {
  serve(createEmptyData());
  const user = userEvent.setup();
  render(MemoryPage);
  render(Toaster);
  await user.click(await screen.findByRole("button", { name: "Add user memory" }));
  await user.type(screen.getByRole("textbox", { name: "Content" }), "Use metric units");
  await user.type(screen.getByRole("textbox", { name: /Keywords/i }), "units");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Use metric units")).toBeInTheDocument();
  const memory = device.data.memory.memories[0];
  expect(memory).toMatchObject({ kind: "user", created_by: "user" });
  for (let i = 1; i < 30; i++) device.data.memory.memories.push({ ...memory, id: String(i) });
  await user.click(screen.getByRole("button", { name: "Add user memory" }));
  await user.type(screen.getByRole("textbox", { name: "Content" }), "Preserve my draft");
  await user.type(screen.getByRole("textbox", { name: /Keywords/i }), "draft");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(screen.getAllByText(/Up to 30 active user memories/)).toHaveLength(2));
  expect(device.data.memory.memories).toHaveLength(30);
  expect(screen.getByRole("textbox", { name: "Content" })).toHaveValue("Preserve my draft");
});
