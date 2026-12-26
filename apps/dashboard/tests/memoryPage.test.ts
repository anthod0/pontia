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

test("offers only user, fact, and lesson in the memory type filter", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  const filter = await screen.findByRole("combobox", { name: "Type" });
  filter.focus();
  await user.keyboard("{ArrowDown}");
  const options = await screen.findAllByRole("option", { hidden: true });
  expect(options.map((option) => option.textContent?.trim())).toEqual([
    "All",
    "User",
    "Fact",
    "Lesson",
  ]);
});

test("explains where memories come from on a new device", async () => {
  serve(createEmptyData());
  render(MemoryPage);
  expect(await screen.findByText("Memories appear here")).toBeInTheDocument();
  expect(screen.queryByRole("textbox", { name: "Search memories" })).toBeNull();
});

test("navigates connected memories, returns, and saves an edit visible in the list", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  const [first, second] = device.data.memory.memories;
  const row = await screen.findByRole("button", { name: /Dashboard 的 Settings/, expanded: false });
  await user.click(row);
  const panel = row.closest("li")!;
  await user.click(
    await within(panel).findByRole("button", { name: new RegExp(second.content.slice(0, 12)) }),
  );
  await user.click(within(panel).getByRole("button", { name: first.content, exact: true }));
  await user.click(within(panel).getByRole("button", { name: "Edit" }));
  const content = within(panel).getByRole("textbox", { name: "Content" });
  await user.clear(content);
  await user.type(content, "A revised decision");
  await user.click(within(panel).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(device.data.memory.memories[0].content).toBe("A revised decision"));
  await waitFor(() => expect(row).toHaveTextContent("A revised decision"));
});

test("adds and removes a connection from the selected memory", async () => {
  const user = userEvent.setup();
  render(MemoryPage);
  const [, , , target] = device.data.memory.memories;
  await user.type(await screen.findByRole("textbox", { name: "Search memories" }), "统一放在");
  await screen.findByText("1 matching memory");
  const panel = screen.getByRole("listitem");
  await user.click(within(panel).getByRole("button"));
  await user.click(await within(panel).findByRole("button", { name: "Link", exact: true }));
  await user.type(await screen.findByPlaceholderText("Search memories to link"), "0.8.5");
  await user.click(screen.getByText(target.content, { selector: "button span" }));
  const linked = await within(panel).findByRole("button", { name: new RegExp("发布 Pontia") });
  const row = linked.closest("li")!;
  await user.click(within(row).getByRole("button", { name: "Unlink" }));
  await waitFor(() =>
    expect(within(panel).queryByRole("button", { name: new RegExp("发布 Pontia") })).toBeNull(),
  );
});

test("expands a list entry, saves its content, and collapses it with the keyboard", async () => {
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
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(memory).toMatchObject({ content: "First line\nSecond line" }));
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

test("creates a user memory on a new device and reports a full user memory list", async () => {
  serve(createEmptyData());
  const user = userEvent.setup();
  render(MemoryPage);
  render(Toaster);
  await user.click(await screen.findByRole("button", { name: "Add user memory" }));
  await user.type(screen.getByRole("textbox", { name: "Content" }), "Use metric units");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Use metric units")).toBeInTheDocument();
  const memory = device.data.memory.memories[0];
  expect(memory).toMatchObject({ kind: "user", created_by: "user" });
  for (let i = 1; i < 30; i++) device.data.memory.memories.push({ ...memory, id: String(i) });
  await user.click(screen.getByRole("button", { name: "Add user memory" }));
  await user.type(screen.getByRole("textbox", { name: "Content" }), "Preserve my draft");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(screen.getAllByText(/Up to 30 active user memories/)).toHaveLength(2));
  expect(device.data.memory.memories).toHaveLength(30);
  expect(screen.getByRole("textbox", { name: "Content" })).toHaveValue("Preserve my draft");
});
