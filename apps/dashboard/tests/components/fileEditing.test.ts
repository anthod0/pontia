import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import FilePreviewPanel from "../../src/components/chat/FilePreviewPanel.svelte";
import { testDevice } from "../deviceFixture";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function openFile(writable = true, etag = '"first"', path = "/work/a & b.md", mobile = false) {
  const fetch = vi
    .fn()
    .mockResolvedValueOnce(
      Response.json({ kind: "file", writable, binary: false, media_type: "text/markdown" }),
    )
    .mockResolvedValueOnce(new Response("\uFEFF# Original\r\n", { headers: { ETag: etag } }));
  vi.stubGlobal("fetch", fetch);
  const onclose = vi.fn();
  render(FilePreviewPanel, {
    props: {
      target: { device: testDevice, sessionId: "s/1", path },
      onclose,
      openFile: mobile ? vi.fn() : undefined,
    },
  });
  return { fetch, onclose };
}

const button = (name: string) => screen.getByRole("button", { name });

const tab = (name: string) => screen.getByRole("tab", { name });

async function edit() {
  await fireEvent.click(await screen.findByRole("tab", { name: "Edit" }));
  const input = screen.getByRole("textbox");
  expect(input).toHaveValue("# Original\n");
  expect(button("Save")).toBeDisabled();
  await fireEvent.input(input, { target: { value: "# Draft\n" } });
  return input;
}

test.each([
  [false, '"v"'],
  [true, 'W/"weak"'],
  [true, ""],
] as const)("requires write access and a strong ETag (%s, %s)", async (writable, etag) => {
  openFile(writable, etag);
  await screen.findByRole("heading", { name: "Original" });
  expect(screen.getAllByRole("tab")).toEqual([tab("Preview"), tab("Source")]);
});

test("marks the filename only while the draft differs from the original", async () => {
  openFile(true, '"first"', "/work/guide.md");
  await fireEvent.click(await screen.findByRole("tab", { name: "Edit" }));
  const heading = screen.getByRole("heading", { name: "guide.md" });
  const input = screen.getByRole("textbox");
  await fireEvent.input(input, { target: { value: "# Draft" } });
  expect(heading).toHaveAccessibleName("guide.md *");
  await fireEvent.input(input, { target: { value: "# Original\n" } });
  expect(heading).toHaveAccessibleName("guide.md");
});

test.each(["Preview", "Source"])("guards switching from edit to %s", async (mode) => {
  openFile();
  const input = await edit();
  expect(screen.getAllByRole("tab")).toEqual([tab("Preview"), tab("Source"), tab("Edit")]);
  expect(screen.queryByTitle("Unsaved changes")).toBeNull();
  expect(button("Save")).toBeEnabled();
  const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  await fireEvent.click(tab(mode));
  expect(tab("Edit")).toHaveAttribute("aria-selected", "true");
  expect(input).toHaveValue("# Draft\n");
  await fireEvent.click(tab(mode));
  expect(confirm).toHaveBeenCalledTimes(2);
  expect(tab(mode)).toHaveAttribute("aria-selected", "true");
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("mobile code files switch between source and edit with footer actions", async () => {
  openFile(true, '"first"', "/work/test.ts", true);
  await screen.findByRole("tab", { name: "Edit" });
  expect(screen.getAllByRole("tab")).toEqual([tab("Source"), tab("Edit")]);
  expect(tab("Source")).toHaveAttribute("aria-selected", "true");
  await fireEvent.click(tab("Edit"));
  expect(button("Save").closest("footer")).toBeTruthy();
  expect(button("Cancel").closest("footer")).toBeTruthy();
  await fireEvent.click(tab("Source"));
  expect(tab("Source")).toHaveAttribute("aria-selected", "true");
  expect(button("Copy")).toBeInTheDocument();
});

test.each(["ctrlKey", "metaKey"])(
  "saves with %s+S and uses the returned version for the next save",
  async (key) => {
    const { fetch } = openFile();
    fetch
      .mockResolvedValueOnce(Response.json({ version: '"second"' }))
      .mockResolvedValueOnce(Response.json({ version: '"third"' }));
    const input = await edit();
    await fireEvent.keyDown(input, { key: "s", [key]: true });
    await screen.findByRole("heading", { name: "Draft" });
    const [url, init] = fetch.mock.calls[2];
    expect(url).toBe("/api/v1/sessions/s%2F1/files/content?path=%2Fwork%2Fa+%26+b.md");
    expect(init.method).toBe("PUT");
    expect(init.headers.get("Content-Type")).toBe("application/json");
    expect(JSON.parse(init.body)).toEqual({
      text: "\uFEFF# Draft\r\n",
      expectedVersion: '"first"',
    });
    await fireEvent.click(tab("Edit"));
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "# Updated" } });
    await fireEvent.click(button("Save"));
    await screen.findByRole("heading", { name: "Updated" });
    expect(JSON.parse(fetch.mock.calls[3][1].body).expectedVersion).toBe('"second"');
  },
);

test("a conflict preserves the draft until the user confirms a reload", async () => {
  const { fetch } = openFile();
  fetch
    .mockResolvedValueOnce(Response.json({ error: { code: "file_conflict" } }, { status: 409 }))
    .mockResolvedValueOnce(Response.json({ kind: "file", writable: false }))
    .mockResolvedValueOnce(new Response("# External"));
  await edit();
  await fireEvent.click(button("Save"));
  await screen.findByRole("alert");
  vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  await fireEvent.click(button("Refresh"));
  expect(screen.getByRole("textbox")).toHaveValue("# Draft\n");
  await fireEvent.click(button("Refresh"));
  await screen.findByRole("heading", { name: "External" });
});

test("rejecting close or cancel retains unsaved changes", async () => {
  const { onclose } = openFile();
  await edit();
  vi.spyOn(window, "confirm")
    .mockReturnValueOnce(false)
    .mockReturnValueOnce(false)
    .mockReturnValueOnce(true);
  await fireEvent.click(button("Close file"));
  expect(onclose).not.toHaveBeenCalled();
  await fireEvent.click(button("Cancel"));
  expect(screen.getByRole("textbox")).toHaveValue("# Draft\n");
  await fireEvent.click(button("Cancel"));
  await screen.findByRole("heading", { name: "Original" });
});

test("going back to the folder requires confirmation when the draft is dirty", async () => {
  const inspection = {
    kind: "directory" as const,
    entries: [{ kind: "file" as const, name: "notes.md", path: "/work/notes.md" }],
    truncated: false,
  };
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(
        Response.json({ kind: "file", writable: true, binary: false, media_type: "text/markdown" }),
      )
      .mockResolvedValueOnce(new Response("# Original\n", { headers: { ETag: '"one"' } })),
  );
  render(FilePreviewPanel, {
    props: {
      target: { device: testDevice, sessionId: "s", path: "/work", inspection },
      onclose: vi.fn(),
    },
  });
  await fireEvent.click(await screen.findByTitle("notes.md"));
  await edit();
  vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  await fireEvent.click(button("Back"));
  expect(screen.getByRole("textbox")).toHaveValue("# Draft\n");
  await fireEvent.click(button("Back"));
  expect(await screen.findByTitle("notes.md")).toHaveRole("button");
});
