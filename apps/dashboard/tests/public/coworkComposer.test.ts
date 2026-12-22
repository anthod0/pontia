import { CoworkApi } from "../../src/features/cowork/api";
import { fireEvent, render, screen, setup as setupRender, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import FileDropZone from "../../src/components/chat/FileDropZone.svelte";
import FileAttachments from "../../src/features/cowork/FileAttachments.svelte";
import Composer from "../../src/features/cowork/Composer.svelte";
import * as coworkContext from "../../src/features/cowork/context";
import * as hostContext from "../../src/device/hostContext";

afterEach(() => vi.restoreAllMocks());

async function setup(dmPeerId?: string) {
  await setupRender();
  const cowork = vi.fn().mockResolvedValue({});
  const coworkUpload = vi.fn(
    async (
      _team: string,
      _channel: string,
      file: File,
      _signal: AbortSignal,
      reserved: (id: string) => void,
      progress: (percent: number) => void,
    ) => {
      reserved(file.name);
      progress(100);
    },
  );
  const deliverSelfTrigger = vi.fn();
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({
    api: new CoworkApi(cowork),
    coworkUpload,
    deliverSelfTrigger,
    userId: "me",
  } as unknown as ReturnType<typeof coworkContext.useCowork>);
  vi.spyOn(hostContext, "useDashboardHost").mockReturnValue({} as hostContext.DashboardHost);
  const { unmount } = render(
    Composer,
    {
      teamId: "studio",
      channelId: dmPeerId ?? "general",
      dmPeerId,
      label: "general",
      members: { members: [], bots: [] },
      onlineUserIds: [],
      refresh: async () => {},
    },
    { wrapper: FileDropZone },
  );
  return { cowork, coworkUpload, deliverSelfTrigger, unmount };
}

const image = new File(["image"], "design.png", { type: "image/png" });
const notes = new File(["text"], "notes.txt", { type: "text/plain" });

test("removing and unmounting staged files deletes reservations and releases thumbnails", async () => {
  const { cowork, unmount } = await setup();
  vi.spyOn(URL, "createObjectURL")
    .mockReturnValueOnce("blob:first")
    .mockReturnValueOnce("blob:second");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const picker = screen.getByLabelText("Select files");
  const user = userEvent.setup();
  await user.upload(picker, [image, notes]);
  expect(screen.getByRole("img", { name: image.name })).toHaveAttribute("src", "blob:first");
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
  await user.click(screen.getByRole("button", { name: "Enlarge design.png" }));
  expect(await screen.findByRole("dialog")).toHaveAccessibleName("design.png");
  await user.click(screen.getByRole("button", { name: "Close", exact: true }));
  await user.click(screen.getByRole("button", { name: "Remove attachment design.png" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(revoke.mock.calls).toEqual([["blob:first"]]);
  expect(screen.getByRole("button", { name: "Remove attachment notes.txt" })).toBeEnabled();
  await user.upload(picker, image);
  expect(screen.getByRole("img", { name: image.name })).toHaveAttribute("src", "blob:second");
  await unmount();
  expect(revoke.mock.calls).toEqual([["blob:first"], ["blob:second"]]);
  expect(cowork.mock.calls.map(([path, , options]) => [path, options.method])).toEqual([
    ["/teams/studio/files/design.png", "DELETE"],
    ["/teams/studio/files/notes.txt", "DELETE"],
    ["/teams/studio/files/design.png", "DELETE"],
  ]);
});

test("pasted and dropped files survive a failed send and clear after sending their IDs", async () => {
  const { cowork } = await setup();
  cowork.mockRejectedValueOnce(Error("offline"));
  const editor = screen.getByRole("textbox");
  await fireEvent.paste(editor, { clipboardData: { files: [notes], types: ["Files"] } });
  await fireEvent.drop(editor, {
    dataTransfer: { types: ["Files"], files: [new File(["{}"], "data.json")] },
  });
  await userEvent.setup().type(editor, "Review");
  const send = screen.getByRole("button", { name: "Send" });
  await fireEvent.click(send);
  expect(cowork).toHaveBeenCalledWith("/teams/studio/channels/general/messages", {
    body: "Review",
    mentions: [],
    attachment_ids: ["notes.txt", "data.json"],
  });
  expect(screen.getAllByRole("button", { name: /Remove attachment/ })).toHaveLength(2);
  await waitFor(() => expect(send).toBeEnabled());
  await fireEvent.click(send);
  await waitFor(() =>
    expect(screen.queryAllByRole("button", { name: /Remove attachment/ })).toHaveLength(0),
  );
  expect(cowork).toHaveBeenCalledTimes(2);
});

test("cancel before reservation finishes aborts the upload and deletes the late reservation", async () => {
  const { cowork, coworkUpload } = await setup();
  let finish!: () => void;
  let signal!: AbortSignal;
  coworkUpload.mockImplementationOnce(async (_team, _channel, _file, uploadSignal, reserved) => {
    signal = uploadSignal;
    await new Promise<void>((resolve) => {
      finish = resolve;
    });
    reserved("late");
    signal.throwIfAborted();
  });
  const user = userEvent.setup();
  await user.upload(screen.getByLabelText("Select files"), notes);
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Remove attachment notes.txt" }));
  expect(signal.aborted).toBe(true);
  finish();
  await waitFor(() =>
    expect(cowork).toHaveBeenCalledExactlyOnceWith("/teams/studio/files/late", undefined, {
      method: "DELETE",
    }),
  );
});

test("a message with attachments leaves self-trigger requests for inbox confirmation", async () => {
  const { cowork, deliverSelfTrigger } = await setup();
  cowork.mockResolvedValue({ self_trigger_requests: [{ request_id: "pending" }] });
  const user = userEvent.setup();
  await user.upload(screen.getByLabelText("Select files"), notes);
  await user.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /Remove attachment/ })).toBeNull(),
  );
  expect(cowork).toHaveBeenCalledWith("/teams/studio/channels/general/messages", {
    body: "",
    mentions: [],
    attachment_ids: ["notes.txt"],
  });
  expect(deliverSelfTrigger).not.toHaveBeenCalled();
});

test("a failed upload can be retried and sent with the new reservation", async () => {
  const { cowork, coworkUpload } = await setup();
  let fail!: () => void;
  coworkUpload.mockImplementationOnce(
    async (_team, _channel, _file, _signal, reserved, progress) => {
      reserved("first");
      progress(42);
      await new Promise<void>((_, reject) => {
        fail = () => reject(Error("offline"));
      });
    },
  );
  const user = userEvent.setup();
  await user.upload(screen.getByLabelText("Select files"), notes);
  expect(screen.getByRole("progressbar", { name: /notes.txt/ })).toHaveAttribute(
    "aria-valuenow",
    "42",
  );
  const send = screen.getByRole("button", { name: "Send" });
  expect(send).toBeDisabled();
  fail();
  await screen.findByRole("img", { name: /Upload failed.*notes.txt/ });
  expect(send).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Retry upload notes.txt" }));
  expect(cowork).toHaveBeenCalledWith("/teams/studio/files/first", undefined, { method: "DELETE" });
  expect(screen.queryByRole("progressbar")).toBeNull();
  await user.click(send);
  expect(cowork).toHaveBeenCalledWith("/teams/studio/channels/general/messages", {
    body: "",
    mentions: [],
    attachment_ids: ["notes.txt"],
  });
});

test("pages between the images attached to a Cowork message", async () => {
  await setupRender();
  const readFile = vi.fn(
    async () => new Response("png", { headers: { "Content-Type": "image/png" } }),
  );
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({ readFile } as unknown as ReturnType<
    typeof coworkContext.useCowork
  >);
  const files = ["first.png", "notes.txt", "second.png"].map((filename) => ({
    id: filename,
    filename,
    size_bytes: 3,
    content_type: filename.endsWith(".png") ? "image/png" : "text/plain",
  }));
  render(FileAttachments, { files, teamId: "studio" });
  await fireEvent.click(screen.getByRole("button", { name: /^second.png/ }));
  expect(await screen.findByRole("dialog")).toHaveAccessibleName("second.png");
  await fireEvent.click(screen.getByRole("button", { name: "Previous image" }));
  expect(screen.getByRole("dialog")).toHaveAccessibleName("first.png");
  expect(screen.getByRole("button", { name: "Previous image" })).toBeDisabled();
});

test.each([undefined, "peer"])(
  "blocks secrets before sending and keeps the draft (DM peer: %s)",
  async (peer) => {
    const { cowork } = await setup(peer);
    const { toast } = await import("svelte-sonner");
    const warning = vi.spyOn(toast, "error");
    const editor = screen.getByRole("textbox");
    const send = screen.getByRole("button", { name: "Send" });
    const user = userEvent.setup();
    const secret = "sk-" + "1234567890abcdef";
    await user.type(editor, secret);
    await user.click(send);
    expect(warning).toHaveBeenCalledWith("Secret detected. Remove it before sharing this text.");
    expect(cowork).not.toHaveBeenCalled();
    expect(editor).toHaveTextContent(secret);
    await user.clear(editor);
    await user.type(editor, "Ready for review");
    await user.click(send);
    expect(cowork).toHaveBeenCalledExactlyOnceWith(
      "/teams/studio/channels/" + (peer ?? "general") + "/messages",
      {
        body: "Ready for review",
        mentions: [],
      },
    );
  },
);

test.each([
  ["budget.xlsx", 26 * 1024 * 1024, "25 MiB"],
  ["memo.docx", 7, "Unable to preview"],
] as const)(
  "opens %s on demand with a download fallback",
  async (filename, size_bytes, message) => {
    await setupRender();
    const readFile = vi.fn().mockResolvedValue(new Response("damaged"));
    vi.spyOn(coworkContext, "useCowork").mockReturnValue({ readFile } as unknown as ReturnType<
      typeof coworkContext.useCowork
    >);
    const files = [
      { id: filename, filename, size_bytes, content_type: "application/octet-stream" },
    ];
    render(FileAttachments, { files, teamId: "studio" });
    expect(readFile).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: new RegExp("^" + filename) }));
    expect(await screen.findByRole("alert")).toHaveTextContent(message);
    expect(screen.getByRole("button", { name: "Download" })).toBeVisible();
    expect(readFile).toHaveBeenCalledTimes(size_bytes > 25 * 1024 * 1024 ? 0 : 1);
  },
);
