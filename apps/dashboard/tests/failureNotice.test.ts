import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import * as clipboard from "../src/lib/copyText";
import FailureNotice from "../src/lib/components/FailureNotice.svelte";

test("expands a classified failure and copies its full diagnostic context", async () => {
  const writeText = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  try {
    const failure = {
      category: "auth" as const,
      summary: "Account expired",
      code: "401",
      detail: "Provider response",
      retryable: false,
    };
    const onlogin = vi.fn();
    render(FailureNotice, {
      failure,
      client: "Pi",
      sessionId: "s1",
      turnId: "t1",
      eventType: "turn.failed",
      onlogin,
    });
    expect(screen.getByRole("button", { name: "Details" })).toHaveAttribute(
      "aria-expanded",
      "false",
    );
    await fireEvent.click(screen.getByRole("button", { name: "Sign in to Pi" }));
    expect(onlogin).toHaveBeenCalledOnce();
    await fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText(failure.detail)).toBeVisible();
    await fireEvent.click(screen.getByRole("button", { name: "Copy diagnostics" }));
    expect(JSON.parse(writeText.mock.calls[0][0])).toMatchObject({
      ...failure,
      session_id: "s1",
      turn_id: "t1",
      event_type: "turn.failed",
    });
  } finally {
    writeText.mockRestore();
  }
});

test("offers model selection for a quota failure and keeps Retry first for startup", async () => {
  const failure = { category: "quota" as const, summary: "Quota exhausted", retryable: false };
  const onmodel = vi.fn(),
    onretry = vi.fn();
  const { rerender } = render(FailureNotice, { failure, onmodel, onretry });
  expect(screen.queryByRole("button", { name: "Retry" })).not.toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "Start a session with another model" }));
  expect(onmodel).toHaveBeenCalledOnce();
  await rerender({ startup: true });
  expect(screen.getAllByRole("button")[0]).toHaveTextContent("Retry");
});

test("keeps adjacent duplicates together and copies every original diagnostic in order", async () => {
  const first = {
    category: "network" as const,
    summary: "Timeout",
    code: "E1",
    detail: "endpoint A",
    retryable: true,
  };
  const earlier = [first, { ...first, code: "E2" }, { ...first, turn_id: "t3" }];
  const latest = { ...first, detail: "endpoint B" };
  const copy = vi.spyOn(clipboard, "copyText").mockResolvedValue(true);
  try {
    const { rerender } = render(FailureNotice, { failure: first, client: "Pi" });
    await rerender({ earlier, failure: latest, turnId: "t4" });
    expect(screen.getByText("×2")).toBeVisible();
    expect(screen.queryByText("E1")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "3 more", expanded: false }));
    const rows = screen.getAllByRole("button", { name: /Timeout/ });
    expect(rows).toHaveLength(3);
    await fireEvent.click(rows[0]);
    await fireEvent.click(rows[2]);
    expect(rows[0]).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("endpoint B")).toBeVisible();
    await fireEvent.click(screen.getByRole("button", { name: "Copy all diagnostics" }));
    expect(JSON.parse(copy.mock.calls[0][0])).toEqual(
      [...earlier, { ...latest, turn_id: "t4" }].map((item) => ({ ...item, client: "Pi" })),
    );
    expect(screen.getByRole("button", { name: "Copied" })).toBeVisible();
  } finally {
    copy.mockRestore();
  }
});
