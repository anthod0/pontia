import "../../shallowRouting";
import { get } from "svelte/store";
import { mocks, session, turn } from "./fixtures";
import { testDevice } from "../../deviceFixture";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import { createSessionRecentFiles } from "../../../src/lib/sessionRecentFiles";
import SessionChatPreviewHarness from "./SessionChatPreviewHarness.svelte";

test.each([false, true])("locates and mentions a Session file (older record %s)", async (older) => {
  const scroll = vi.fn();
  HTMLElement.prototype.scrollIntoView = scroll;
  try {
    vi.spyOn(window, "matchMedia").mockImplementation(
      (query) =>
        ({
          matches: query === "(min-width: 1024px)",
          addEventListener() {},
          removeEventListener() {},
        }) as MediaQueryList,
    );
    vi.spyOn(testDevice.fileApi, "pathFileContent").mockResolvedValue(new Response("# notes"));
    const recent = createSessionRecentFiles(testDevice.id);
    recent.current = older ? [{ sessionId: "session-1", path: "/work/notes.md" }] : [];
    window.history.pushState({}, "", "/dashboard/chat/session-1" + (older ? "?panel=files" : ""));
    mocks.sessionDetail.set({
      session: session(),
      turns: [turn({ output: { summary: "```attachments\n/work/notes.md\n```" } })],
      queuedMessages: [],
      events: [],
    });
    render(SessionChatPreviewHarness);
    const message = await waitFor(() => {
      const row = document.querySelector<HTMLElement>('[data-chat-role="assistant"]');
      expect(row).toBeInTheDocument();
      return row!;
    });
    if (!older) {
      await fireEvent.click(within(message).getByRole("button", { name: "Preview notes.md" }));
      await fireEvent.click(await screen.findByRole("button", { name: "Close file" }));
      expect(createSessionRecentFiles(testDevice.id).current[0].messageId).toBe(
        message.dataset.chatMessageId,
      );
    }
    const panel = within(await screen.findByRole("complementary"));
    const row = await panel.findByRole("button", { name: "Preview notes.md" });
    await fireEvent.contextMenu(row);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Locate message" }));
    await waitFor(() => expect(message).toHaveAttribute("data-highlighted"));
    expect(scroll.mock.contexts).toContain(message);
    await fireEvent.contextMenu(row);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Quote file" }));
    expect(await screen.findByLabelText("File /work/notes.md")).toBeVisible();
    expect(get(testDevice.chatDraft.chatDraft).trim()).toBe("@/work/notes.md");
  } finally {
    delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    vi.restoreAllMocks();
  }
});
