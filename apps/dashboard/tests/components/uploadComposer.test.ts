import { testDevice } from "../deviceFixture";
import { createEvent, fireEvent, render, screen, within, waitFor } from "@testing-library/svelte";
import { get } from "svelte/store";
import { afterEach, expect, test, vi } from "vitest";
const toast = vi.hoisted(() => ({
  error: vi.fn(),
  warning: vi.fn(),
  dismiss: vi.fn(),
}));
vi.mock("svelte-sonner", () => ({ toast }));
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import UploadAttachments from "../../src/components/chat/UploadAttachments.svelte";
import FileDropZoneHarness from "./FileDropZoneHarness.svelte";
import { loadUploadRecords, saveUploadRecord } from "../../src/lib/uploads/records";
testDevice.access.uploadStorageScope = async () => "composer-test";
afterEach(() => vi.unstubAllGlobals());
async function seed(completed: boolean) {
  const draft = crypto.randomUUID();
  const record = {
    scope: "composer-test",
    draft,
    key: crypto.randomUUID(),
    uploadId: crypto.randomUUID(),
    name: "report.txt",
    size: 3,
    sha256: "a".repeat(64),
  };
  await saveUploadRecord(record);
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async () =>
        new Response(
          JSON.stringify({
            data: {
              upload: {
                upload_id: record.uploadId,
                name: record.name,
                size: 3,
                sha256: record.sha256,
                offset: completed ? 3 : 0,
                completed,
                path: completed ? "/device/report.txt" : null,
                created_at: "2026-11-03T00:00:00Z",
              },
            },
            meta: {},
            error: null,
          }),
        ),
    ),
  );
  return draft;
}
test("sends attachment-only messages and clears recovery only after successful submission", async () => {
  const draftId = await seed(true);
  const onSubmit = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(MessageComposer, { value: "", draftId, onSubmit });
  const submit = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(submit).toBeEnabled());
  await fireEvent.click(submit);
  await waitFor(() =>
    expect(onSubmit).toHaveBeenCalledWith(
      '<user_uploads note="Temporary files; copy any you need into the workspace.">\n<user_upload path="/device/report.txt">report.txt</user_upload>\n</user_uploads>',
      "immediate",
    ),
  );
  expect(await loadUploadRecords("composer-test", draftId)).toHaveLength(1);
  await waitFor(() => expect(submit).toBeEnabled());
  await fireEvent.click(submit);
  await waitFor(async () => expect(await loadUploadRecords("composer-test", draftId)).toEqual([]));
  expect(submit).toBeDisabled();
});
test("blocks sending unfinished attachments until they are removed", async () => {
  const draftId = await seed(false);
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "Read the report", draftId, onSubmit });
  await screen.findByRole("button", { name: "Remove attachment report.txt" });
  const submit = await screen.findByRole("button", { name: "Send" });
  expect(submit).toBeDisabled();
  await fireEvent.click(screen.getByRole("button", { name: "Remove attachment report.txt" }));
  await waitFor(() => expect(submit).toBeEnabled());
  await fireEvent.click(submit);
  expect(onSubmit).toHaveBeenCalledWith("Read the report", "immediate");
});

test("reports upload failures in a toast instead of beside the file", async () => {
  const draftId = await seed(true);
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      throw new Error("device unreachable");
    }),
  );
  render(MessageComposer, { value: "", draftId, onSubmit: vi.fn() });
  await screen.findByRole("img", { name: "Upload failed: report.txt" });
  expect(screen.queryByText("device unreachable")).not.toBeInTheDocument();
  await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));
  expect(toast.error).toHaveBeenCalledWith(
    "Upload failed: report.txt",
    expect.objectContaining({
      description: expect.stringContaining("device unreachable"),
    }),
  );
});

function clipboard(files: File[], types: string[]) {
  return {
    files,
    types: [...types, ...(files.length ? ["Files"] : [])],
    getData: () => "",
  };
}

test("uploads files pasted into the input", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise(() => {})),
  );
  const draftId = crypto.randomUUID();
  render(MessageComposer, { value: "sk-0123456789abcdefghijkl", draftId, onSubmit: vi.fn() });
  const send = await screen.findByRole("button", { name: "Send" });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const file = new File(["png"], "image.png", { type: "image/png" });
  const pasted = await fireEvent.paste(screen.getByRole("textbox"), {
    clipboardData: clipboard([file], []),
  });
  expect(pasted).toBe(false);
  await screen.findByRole("button", { name: "Remove attachment image.png" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(send).toBeDisabled();
});

test("shows a pasted image as a thumbnail and releases it when the attachment is removed", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise(() => {})),
  );
  const create = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:thumbnail");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  try {
    const draftId = crypto.randomUUID();
    render(MessageComposer, { value: "", draftId, onSubmit: vi.fn() });
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
    );
    const file = new File(["png"], "image.png", { type: "image/png" });
    await fireEvent.paste(screen.getByRole("textbox"), { clipboardData: clipboard([file], []) });
    expect(await screen.findByRole("img", { name: "image.png" })).toHaveAttribute(
      "src",
      "blob:thumbnail",
    );
    expect(create).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByRole("button", { name: "Remove attachment image.png" }));
    await waitFor(() => expect(revoke).toHaveBeenCalledWith("blob:thumbnail"));
    expect(screen.queryByRole("img", { name: "image.png" })).not.toBeInTheDocument();
  } finally {
    create.mockRestore();
    revoke.mockRestore();
  }
});

test("keeps a completed image thumbnail when the attachment component remounts", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, init: RequestInit) => {
      const headers = new Headers(init.headers);
      const upload = {
        upload_id: headers.get("Idempotency-Key") ?? crypto.randomUUID(),
        name: "image.png",
        size: 3,
        sha256: "b29814cf5792e684cd75b6e9f5464fe3f49088c3f3acbbbd55124d28c59b2073",
        offset: 3,
        completed: true,
        path: "/device/image.png",
        created_at: "2026-11-27T00:00:00Z",
      };
      return new Response(JSON.stringify({ data: { upload }, error: null, meta: {} }));
    }),
  );
  const create = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:completed-thumbnail");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const draft = testDevice.uploadDrafts.getRetainedUploadDraft(crypto.randomUUID());
  try {
    await draft.initialized;
    await draft.add([new File(["png"], "image.png", { type: "image/png" })]);
    await waitFor(() => expect(get(draft).items[0]?.status).toBe("complete"));
    expect(get(draft).items[0].file).toBeUndefined();

    const first = render(UploadAttachments, { draft });
    const thumbnail = await screen.findByRole("img", { name: "image.png" });
    expect(thumbnail).toHaveAttribute("src", "blob:completed-thumbnail");
    first.unmount();
    expect(revoke).not.toHaveBeenCalled();

    render(UploadAttachments, { draft });
    expect(await screen.findByRole("img", { name: "image.png" })).toHaveAttribute(
      "src",
      "blob:completed-thumbnail",
    );
    expect(create).toHaveBeenCalledTimes(1);
    expect(revoke).not.toHaveBeenCalled();
  } finally {
    await draft.clear();
    create.mockRestore();
    revoke.mockRestore();
  }
});

test("uploads files dropped anywhere on the main panel, showing the overlay while they are dragged", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise(() => {})),
  );
  render(FileDropZoneHarness, { draftId: crypto.randomUUID() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const feed = screen.getByText("Conversation feed");
  const dataTransfer = clipboard([new File(["pdf"], "notes.pdf", { type: "application/pdf" })], []);
  await fireEvent.dragEnter(feed, { dataTransfer });
  expect(screen.getByText("Release to add to your message")).toBeInTheDocument();
  expect(screen.getByText("Multiple files supported · Up to 1 GiB each")).toBeInTheDocument();
  expect(screen.getByRole("textbox").closest("form")).toHaveClass("border-primary");
  await fireEvent.dragEnter(screen.getByRole("textbox"), { dataTransfer });
  await fireEvent.dragLeave(feed, { dataTransfer });
  expect(screen.getByText("Release to add to your message")).toBeInTheDocument();
  expect(await fireEvent.drop(screen.getByRole("textbox"), { dataTransfer })).toBe(false);
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
  await screen.findByRole("button", { name: "Remove attachment notes.pdf" });
  expect(screen.getByRole("textbox")).toHaveTextContent("");
});

test("hides the overlay when the drag leaves the main panel", async () => {
  render(FileDropZoneHarness, { draftId: crypto.randomUUID() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const feed = screen.getByText("Conversation feed");
  const textbox = screen.getByRole("textbox");
  const dataTransfer = clipboard([new File(["a"], "a.txt")], []);
  await fireEvent.dragEnter(feed, { dataTransfer });
  await fireEvent.dragEnter(textbox, { dataTransfer });
  await fireEvent.dragLeave(feed, { dataTransfer });
  await fireEvent.dragLeave(textbox, { dataTransfer });
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
  // A re-rendered element never sends its leave; leaving toward the sidebar still clears the overlay.
  await fireEvent.dragEnter(feed, { dataTransfer });
  await fireEvent.dragEnter(textbox, { dataTransfer });
  // jsdom has no DragEvent, so set the leave's destination by hand.
  const leave = createEvent.dragLeave(textbox, { dataTransfer });
  Object.defineProperty(leave, "relatedTarget", {
    value: screen.getByText("Sidebar"),
  });
  await fireEvent(textbox, leave);
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
});

test("leaves drops on the Bot side panel alone", async () => {
  render(FileDropZoneHarness, { draftId: crypto.randomUUID() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const panel = screen.getByText("Bot side panel");
  const dataTransfer = clipboard([new File(["a"], "a.txt")], []);
  await fireEvent.dragEnter(panel, { dataTransfer });
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
  expect(await fireEvent.drop(panel, { dataTransfer })).toBe(true);
  expect(screen.queryByRole("button", { name: "Remove attachment a.txt" })).not.toBeInTheDocument();
});

test("refuses dropped files while the composer is busy and says why", async () => {
  const view = render(FileDropZoneHarness, { draftId: crypto.randomUUID() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  await view.rerender({ busy: true });
  const feed = screen.getByText("Conversation feed");
  const dataTransfer = {
    ...clipboard([new File(["a"], "a.txt")], []),
    dropEffect: "copy",
  };
  await fireEvent.dragEnter(feed, { dataTransfer });
  expect(await fireEvent.dragOver(feed, { dataTransfer })).toBe(false);
  expect(dataTransfer.dropEffect).toBe("none");
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
  expect(screen.getByText("Can't add files right now")).toBeInTheDocument();
  await screen.findByText("A message is being sent. Add files after it finishes.");
  expect(screen.getByRole("textbox").closest("form")).not.toHaveClass("border-primary");
  expect(await fireEvent.drop(feed, { dataTransfer })).toBe(false);
  expect(screen.queryByText("Can't add files right now")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Remove attachment a.txt" })).not.toBeInTheDocument();
});

test("ignores drags that carry no files", async () => {
  render(FileDropZoneHarness, { draftId: crypto.randomUUID() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  await fireEvent.dragEnter(screen.getByText("Conversation feed"), {
    dataTransfer: clipboard([], ["text/plain"]),
  });
  expect(screen.queryByText("Release to add to your message")).not.toBeInTheDocument();
});

test("keeps rich text pastes that carry a rendered image as text", async () => {
  const draftId = crypto.randomUUID();
  render(MessageComposer, { value: "", draftId, onSubmit: vi.fn() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const file = new File(["png"], "image.png", { type: "image/png" });
  const pasted = await fireEvent.paste(screen.getByRole("textbox"), {
    clipboardData: clipboard([file], ["text/plain", "text/rtf"]),
  });
  expect(pasted).toBe(true);
  expect(
    screen.queryByRole("button", { name: "Remove attachment image.png" }),
  ).not.toBeInTheDocument();
});

test("reports a failed attachment cleanup in a persistent toast whose Retry action clears it", async () => {
  const draftId = await seed(true);
  const onSubmit = vi.fn().mockResolvedValue(true);
  const view = render(MessageComposer, { value: "", draftId, onSubmit });
  const submit = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(submit).toBeEnabled());
  const records = await import("../../src/lib/uploads/records");
  const remove = vi
    .spyOn(records, "removeUploadRecord")
    .mockRejectedValueOnce(new Error("storage locked"));
  toast.error.mockClear();
  await fireEvent.click(submit);
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledExactlyOnceWith(
      "storage locked",
      expect.objectContaining({
        id: "composer-submit-error",
        duration: Number.POSITIVE_INFINITY,
        action: expect.objectContaining({ label: "Retry" }),
      }),
    ),
  );
  expect(screen.queryByText("storage locked")).not.toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await screen.findByRole("button", { name: "Dismiss sent attachments" });
  remove.mockRestore();
  const action = (
    toast.error.mock.lastCall![1] as {
      action: { onClick: (event: MouseEvent) => void };
    }
  ).action;
  await view.rerender({ disabled: true });
  const blocked = new MouseEvent("click", { cancelable: true });
  action.onClick(blocked);
  expect(blocked.defaultPrevented).toBe(true);
  await view.rerender({ disabled: false });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Dismiss sent attachments" })).toBeEnabled(),
  );
  action.onClick(new MouseEvent("click", { cancelable: true }));
  await waitFor(async () => expect(await loadUploadRecords("composer-test", draftId)).toEqual([]));
  expect(onSubmit).toHaveBeenCalledOnce();
  expect(toast.dismiss).toHaveBeenCalledWith("composer-submit-error");
});

test("opens the clicked pending image and keeps removal independent of the gallery", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => new Promise(() => {})),
  );
  render(MessageComposer, { value: "", draftId: crypto.randomUUID(), onSubmit: vi.fn() });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  const files = ["first.png", "notes.txt", "second.png"].map(
    (name) =>
      new File(["bytes"], name, { type: name.endsWith(".png") ? "image/png" : "text/plain" }),
  );
  await fireEvent.paste(screen.getByRole("textbox"), { clipboardData: clipboard(files, []) });
  await fireEvent.click(await screen.findByRole("button", { name: "Enlarge second.png" }));
  const viewer = within(await screen.findByRole("dialog"));
  expect(viewer.getByRole("heading", { name: "second.png", hidden: true })).toBeInTheDocument();
  await fireEvent.click(viewer.getByRole("button", { name: "Previous image" }));
  expect(viewer.getByRole("heading", { name: "first.png", hidden: true })).toBeInTheDocument();
  await fireEvent.click(viewer.getByRole("button", { name: "Close", exact: true }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  await fireEvent.click(screen.getByRole("button", { name: "Remove attachment second.png" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: "Enlarge second.png" })).not.toBeInTheDocument(),
  );
  expect(screen.getByRole("button", { name: "Enlarge first.png" })).toBeInTheDocument();
});

test("restores a completed image thumbnail from the device after reloading a draft", async () => {
  const draftId = crypto.randomUUID();
  const id = crypto.randomUUID();
  await saveUploadRecord({
    scope: "composer-test",
    draft: draftId,
    key: id,
    uploadId: id,
    name: "restored.png",
    size: 3,
    sha256: "a".repeat(64),
  });
  const fetch = vi.fn(async (url: string) =>
    url.endsWith("/image")
      ? new Response("png", { headers: { "Content-Type": "image/png" } })
      : Response.json({
          data: {
            upload: {
              upload_id: id,
              name: "restored.png",
              size: 3,
              offset: 3,
              completed: true,
              path: "/device/restored.png",
            },
          },
        }),
  );
  vi.stubGlobal("fetch", fetch);
  const draft = testDevice.uploadDrafts.createUploadDraft(draftId);
  try {
    render(UploadAttachments, { draft });
    await screen.findByRole("button", { name: "Enlarge restored.png" });
    expect(fetch).toHaveBeenCalledWith(`/api/v1/uploads/${id}/image`, expect.anything());
    expect(get(draft).items[0].status).toBe("complete");
  } finally {
    await draft.clear();
    draft.destroy();
  }
});
