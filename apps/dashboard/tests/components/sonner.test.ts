import { ApiError } from "../../src/api/errors";
import { render, screen, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";
import { toast } from "svelte-sonner";
import { afterEach, expect, test, vi } from "vitest";
import ErrorToast from "../../src/lib/components/ErrorToast.svelte";
import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte";

const { isMobileShell } = vi.hoisted(() => ({ isMobileShell: vi.fn(() => false) }));
vi.mock("../../src/lib/hooks/shellMode.svelte", () => ({ isMobileShell }));

afterEach(() => toast.dismiss());

test("shows desktop notifications with live-region roles by type", async () => {
  isMobileShell.mockReturnValue(false);
  render(Toaster);

  toast.error("Upload failed", { duration: Number.POSITIVE_INFINITY });
  toast.success("Saved", { duration: Number.POSITIVE_INFINITY });

  toast.info("Setup skipped");
  expect(await screen.findByText("Setup skipped")).toBeInTheDocument();

  const failed = await screen.findByText("Upload failed");
  expect(failed.closest("[data-sonner-toast]")).toHaveAttribute("role", "alert");
  await waitFor(() =>
    expect(screen.getByText("Saved").closest("[data-sonner-toast]")).toHaveAttribute(
      "role",
      "status",
    ),
  );
});

test("filters mobile confirmations and keeps warnings, errors and actions", async () => {
  isMobileShell.mockReturnValue(true);
  render(Toaster);

  toast.success("Copied");
  toast.info("Setup skipped on mobile", { description: "Setup details" });
  toast.warning("Offline");
  toast.error("Copy failed");
  const onClick = vi.fn();
  toast.success("Cancelled", { action: { label: "Undo", onClick } });
  toast.info("Popup blocked", { action: { label: "Open", onClick } });
  await tick();

  expect(screen.queryByText("Copied")).toBeNull();
  expect(screen.queryByText("Setup skipped on mobile")).toBeNull();
  expect(screen.getByText("Offline")).toBeInTheDocument();
  expect(screen.getByText("Copy failed")).toBeInTheDocument();
  screen.getByRole("button", { name: "Undo" }).click();
  screen.getByRole("button", { name: "Open" }).click();
  expect(onClick).toHaveBeenCalledTimes(2);
});

test("coalesces a repeated failure and bounds server diagnostics", async () => {
  render(Toaster);
  const message = "接続失敗".repeat(64) + "\nserver traceback";
  render(ErrorToast, { message });
  render(ErrorToast, { message });
  const title = await screen.findByText(/^接続失敗/);
  const alert = title.closest('[role="alert"]');
  expect(alert).toBeInTheDocument();
  expect(Array.from(title.textContent.trim()).length).toBeLessThanOrEqual(36);
  expect(alert).not.toHaveTextContent("server traceback");
  expect(screen.getAllByText(/^接続失敗/)).toHaveLength(1);
});

test.each([
  new DOMException("Connection was superseded", "AbortError"),
  Object.assign(new Error("page disposed"), { name: "AbortError" }),
  new TypeError("signal is aborted without reason"),
  "The operation was aborted.",
])("suppresses request cancellation and its retry prompt: %s", async (message) => {
  isMobileShell.mockReturnValue(true);
  render(Toaster);
  render(ErrorToast, { message, retry: vi.fn() });
  await tick();
  expect(toast.getActiveToasts().filter((item) => item.type === "error")).toHaveLength(0);
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

test.each([
  new ApiError("signal is aborted without reason", "request_failed", 500),
  new DOMException("The operation timed out.", "TimeoutError"),
  new TypeError("Failed to fetch"),
  new Error("Transaction aborted by service"),
])("keeps actionable failures visible: %s", async (error) => {
  render(Toaster);
  render(ErrorToast, { message: error });
  expect(await screen.findByText(error.message)).toBeInTheDocument();
});
