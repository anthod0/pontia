import { fireEvent, render, screen, setup as setupRender, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import FileDropZone from "../../src/components/chat/FileDropZone.svelte";
import Composer from "../../src/features/cowork/Composer.svelte";
import * as coworkContext from "../../src/features/cowork/context";
import * as hostContext from "../../src/device/hostContext";

afterEach(() => vi.restoreAllMocks());

async function setup() {
  await setupRender();
  const cowork = vi.fn().mockResolvedValue({});
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({
    cowork,
    userId: "me",
  } as unknown as ReturnType<typeof coworkContext.useCowork>);
  vi.spyOn(hostContext, "useDashboardHost").mockReturnValue({} as hostContext.DashboardHost);
  const { unmount } = render(
    Composer,
    {
      teamId: "studio",
      path: "/messages",
      label: "general",
      members: { members: [], bots: [] },
      onlineUserIds: [],
      refresh: async () => {},
    },
    { wrapper: FileDropZone },
  );
  return { cowork, unmount };
}

const image = new File(["image"], "design.png", { type: "image/png" });
const notes = new File(["text"], "notes.txt", { type: "text/plain" });

test("picked files stay local and image previews are released on removal and unmount", async () => {
  const { cowork, unmount } = await setup();
  vi.spyOn(URL, "createObjectURL")
    .mockReturnValueOnce("blob:first")
    .mockReturnValueOnce("blob:second");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const picker = screen.getByLabelText("Select files");
  const user = userEvent.setup();
  await user.upload(picker, [image, notes]);
  expect(screen.getByRole("img", { name: image.name })).toHaveAttribute("src", "blob:first");
  expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Remove attachment design.png" }));
  expect(revoke.mock.calls).toEqual([["blob:first"]]);
  expect(screen.getByRole("button", { name: "Remove attachment notes.txt" })).toBeEnabled();
  await user.upload(picker, image);
  expect(screen.getByRole("img", { name: image.name })).toHaveAttribute("src", "blob:second");
  await unmount();
  expect(revoke.mock.calls).toEqual([["blob:first"], ["blob:second"]]);
  expect(cowork).not.toHaveBeenCalled();
});

test("pasted and dropped files survive a failed send and clear after sending the text", async () => {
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
  expect(cowork).toHaveBeenCalledWith("/messages", { body: "Review", mentions: [] });
  expect(screen.getAllByRole("button", { name: /Remove attachment/ })).toHaveLength(2);
  await waitFor(() => expect(send).toBeEnabled());
  await fireEvent.click(send);
  await waitFor(() =>
    expect(screen.queryAllByRole("button", { name: /Remove attachment/ })).toHaveLength(0),
  );
  expect(cowork).toHaveBeenCalledTimes(2);
});
