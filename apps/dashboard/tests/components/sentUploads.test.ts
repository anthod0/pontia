import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import UploadedFiles from "../../src/components/chat/files/UploadedFiles.svelte";
import SentSecrets from "../../src/components/chat/SentSecrets.svelte";
import { testDevice } from "../deviceFixture";
import { mockFileInfo, VisibleObserver } from "./fileCardFixture";

const sessionId = "upload-session";
function upload(name: string) {
  return { name, path: `/home/user/.pontia/state/uploads/${crypto.randomUUID()}/files/${name}` };
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("keeps filenames visible until the Bot has a file session", async () => {
  const files = [upload("report.pdf")];
  const { rerender } = render(UploadedFiles, { files });
  expect(screen.getByText("report.pdf")).toBeVisible();
  expect(screen.queryByRole("button")).toBeNull();
  await rerender({ sessionId });
  expect(screen.getByRole("button", { name: "Download report.pdf" })).toBeVisible();
});

test("sent files use the session for image, text and download actions", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  const info = mockFileInfo();
  const image = vi.spyOn(testDevice.previews, "imageUrl").mockResolvedValue("blob:diagram");
  const files = ["diagram.png", "notes.md", "report.txt", "bundle.zip"].map(upload);
  render(UploadedFiles, { sessionId, files });
  for (const file of files) {
    expect(info).toHaveBeenCalledWith(sessionId, file.path);
    expect(screen.getByRole("button", { name: `Download ${file.name}` })).toBeVisible();
  }
  for (const name of ["notes.md", "report.txt"]) {
    expect(screen.getByRole("button", { name: `Preview ${name}` })).toBeVisible();
  }
  await fireEvent.click(await screen.findByRole("button", { name: "Enlarge diagram.png" }));
  expect(await screen.findByRole("dialog")).toBeVisible();
  expect(image).toHaveBeenCalledWith(sessionId, files[0].path);
});

test("a cleaned-up upload shows an unavailable notice without actions", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  const file = upload("gone.png");
  mockFileInfo({ [file.path]: null });
  render(UploadedFiles, { sessionId, files: [file] });
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByRole("button")).toBeNull();
});

test("sent secrets show as capsules with their label and masked value", () => {
  render(SentSecrets, {
    secrets: [
      { path: "/s/1", label: "OpenAI key", masked: "sk-…abcd" },
      { path: "/s/2", masked: "ghp_…wxyz" },
    ],
  });
  const items = screen.getAllByRole("listitem");
  expect(within(items[0]).getByText("OpenAI key")).toHaveClass("font-medium");
  expect(within(items[0]).getByText("sk-…abcd")).toHaveClass("truncate", "font-mono");
  expect(within(items[1]).getByText("ghp_…wxyz")).toBeInTheDocument();
});
