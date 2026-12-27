import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import Page from "../../src/routes/[[handle=handle]]/settings/secrets/+page.svelte";
import * as clipboard from "../../src/lib/copyText";

const secret = {
  name: "Dev",
  path: "/device/secrets/Dev",
  masked_preview: "sk-1••••abcd",
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
};
beforeEach(() => {
  vi.spyOn(testDevice.api, "listSecrets").mockResolvedValue({
    secrets: [secret],
    next_cursor: null,
  });
});
afterEach(() => vi.restoreAllMocks());

test("reads on reveal, clears on hide and discards a late response after leaving", async () => {
  const read = vi.spyOn(testDevice.api, "readSecretValue").mockResolvedValueOnce("temporary value");
  const view = render(Page);
  const show = await screen.findByRole("button", { name: "Show Dev" });
  expect(screen.getByText(secret.masked_preview)).toBeVisible();
  expect(read).not.toHaveBeenCalled();
  await fireEvent.click(show);
  expect(await screen.findByText("temporary value")).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Hide Dev" }));
  expect(screen.queryByText("temporary value")).toBeNull();
  const pending = Promise.withResolvers<string>();
  read.mockReturnValueOnce(pending.promise);
  await fireEvent.click(show);
  await fireEvent(window, new Event("pagehide"));
  expect(read.mock.calls[1][1].aborted).toBe(true);
  pending.resolve("stale value");
  await pending.promise;
  expect(screen.queryByText("stale value")).toBeNull();
  read.mockResolvedValueOnce("new value");
  await fireEvent.click(show);
  expect(await screen.findByText("new value")).toBeVisible();
  view.unmount();
  expect(screen.queryByText("new value")).toBeNull();
});

test("copies a freshly requested value without revealing it", async () => {
  const read = vi.spyOn(testDevice.api, "readSecretValue").mockResolvedValue("copy only");
  const copy = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  render(Page);
  const more = await screen.findByRole("button", { name: "More actions for Dev" });
  await fireEvent.keyDown(more, { key: "Enter" });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy plaintext" }));
  await waitFor(() => expect(copy).toHaveBeenCalledWith("copy only"));
  expect(read).toHaveBeenCalledTimes(1);
  expect(screen.queryByText("copy only")).toBeNull();
  expect(testDevice.queryClient.getQueryData(["secrets", testDevice.id])).toEqual({
    pages: [{ secrets: [secret], next_cursor: null }],
    pageParams: [undefined],
  });
});

test("labels the row icons and opens rotation for the selected secret", async () => {
  render(Page);
  for (const name of ["Show Dev", "More actions for Dev"]) {
    const button = await screen.findByRole("button", { name });
    expect(button).toHaveAttribute("title", name);
    expect(button).toHaveTextContent(/^$/);
    expect(button.querySelector("svg")).toBeInTheDocument();
  }
  await fireEvent.keyDown(screen.getByRole("button", { name: "More actions for Dev" }), {
    key: "Enter",
  });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Rotate Dev" }));
  expect(await screen.findByRole("dialog", { name: "Rotate Dev" })).toBeVisible();
});

test("keeps the full long name available in the row and confirmations", async () => {
  const name = "LONG_SECRET_".repeat(20);
  vi.mocked(testDevice.api.listSecrets).mockResolvedValue({
    secrets: [{ ...secret, name }],
    next_cursor: null,
  });
  render(Page);
  const title = await screen.findByTitle(name);
  expect(title).toHaveClass("min-w-0", "truncate");
  expect(title).toHaveTextContent(name);
  const more = screen.getByRole("button", { name: `More actions for ${name}` });
  expect(more.parentElement).toHaveClass("shrink-0");
  await fireEvent.keyDown(more, { key: "Enter" });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
  expect(await screen.findByText(`Delete secret ${name}?`)).toHaveClass("wrap-anywhere");
});

test("keeps the update time beside the name while showing and hiding the value", async () => {
  vi.spyOn(testDevice.api, "readSecretValue").mockResolvedValue("temporary value");
  render(Page);
  const title = await screen.findByTitle(secret.name);
  const updated = screen.getByText(/^Updated /);
  expect(updated).toHaveAttribute("datetime", secret.updated_at);
  expect(updated).toHaveClass("shrink-0");
  expect(title.parentElement).toContainElement(updated);
  expect(title.parentElement).not.toContainElement(screen.getByText(secret.masked_preview));

  await fireEvent.click(screen.getByRole("button", { name: "Show Dev" }));
  expect(await screen.findByText("temporary value")).toBeVisible();
  expect(updated).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Hide Dev" }));
  expect(updated).toBeVisible();
});

test("replaces the preview and copies the displayed value without another read", async () => {
  const value = "long".repeat(50) + "\nsecond line";
  const read = vi.spyOn(testDevice.api, "readSecretValue").mockResolvedValue(value);
  const copy = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  render(Page);
  await fireEvent.click(await screen.findByRole("button", { name: "Show Dev" }));
  const button = await screen.findByRole("button", { name: "Copy plaintext" });
  expect(screen.queryByText(secret.masked_preview)).toBeNull();
  await fireEvent.click(button);
  expect(copy).toHaveBeenCalledWith(value);
  expect(read).toHaveBeenCalledTimes(1);
  await fireEvent.click(screen.getByRole("button", { name: "Hide Dev" }));
  expect(button).not.toBeInTheDocument();
  expect(screen.getByText(secret.masked_preview)).toBeVisible();
});

test("loads the next secrets on demand and keeps earlier rows", async () => {
  const list = vi
    .mocked(testDevice.api.listSecrets)
    .mockResolvedValueOnce({ secrets: [secret], next_cursor: "Dev" })
    .mockResolvedValueOnce({ secrets: [{ ...secret, name: "Prod" }], next_cursor: null });
  render(Page);
  const more = await screen.findByRole("button", { name: "Load more" });
  expect(list).toHaveBeenCalledTimes(1);
  await fireEvent.click(more);
  expect(await screen.findByRole("button", { name: "Show Prod" })).toBeEnabled();
  expect(list).toHaveBeenLastCalledWith(expect.objectContaining({ cursor: "Dev" }));
  expect(screen.getByRole("button", { name: "Show Dev" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
});

test("retries the same cursor after an empty page and a failed load", async () => {
  const list = vi
    .mocked(testDevice.api.listSecrets)
    .mockResolvedValueOnce({ secrets: [], next_cursor: "Broken" })
    .mockRejectedValueOnce(new Error("offline"));
  render(Page);
  await fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("button", { name: "Show Dev" })).toBeEnabled();
  expect(list.mock.calls.map(([options]) => options?.cursor)).toEqual([
    undefined,
    "Broken",
    "Broken",
  ]);
});
