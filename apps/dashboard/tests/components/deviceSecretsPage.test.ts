import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import Page from "../../src/routes/[[handle=handle]]/settings/secrets/+page.svelte";
import * as clipboard from "../../src/lib/copyText";

const secret = {
  name: "Dev",
  path: "/device/secrets/Dev",
  masked_preview: "*******",
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
};
beforeEach(() => {
  vi.spyOn(testDevice.api, "listSecrets").mockResolvedValue([secret]);
});
afterEach(() => vi.restoreAllMocks());

test("reads on reveal, clears on hide and discards a late response after leaving", async () => {
  const read = vi.spyOn(testDevice.api, "readSecretValue").mockResolvedValueOnce("temporary value");
  const view = render(Page);
  const show = await screen.findByRole("button", { name: "Show Dev" });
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
  expect(testDevice.queryClient.getQueryData(["secrets", testDevice.id])).toEqual([secret]);
});

test("labels the row icons and opens rotation for the selected secret", async () => {
  render(Page);
  for (const name of ["Show Dev", "Rotate Dev", "More actions for Dev"]) {
    const button = await screen.findByRole("button", { name });
    expect(button).toHaveAttribute("title", name);
    expect(button).toHaveTextContent(/^$/);
    expect(button.querySelector("svg")).toBeInTheDocument();
  }
  await fireEvent.click(screen.getByRole("button", { name: "Rotate Dev" }));
  expect(await screen.findByRole("dialog", { name: "Rotate Dev" })).toBeVisible();
});
