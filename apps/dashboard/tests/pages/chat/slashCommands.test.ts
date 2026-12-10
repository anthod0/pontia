import { stubAnchoredPopupLayout } from "../../components/anchoredPopup";
import { mocks, session } from "./fixtures";
import { testDevice } from "../../deviceFixture";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { get } from "svelte/store";
import { afterEach, expect, test, vi } from "vitest";
const api = testDevice.api;
const { chatDraft } = testDevice.chatDraft;
import type { SessionView } from "../../../src/api/types";

afterEach(() => vi.restoreAllMocks());

const SessionChatPage = (await import("../../../src/pages/SessionChatPage.svelte")).default;
const NewChatPage = (await import("../../../src/pages/NewChatPage.svelte")).default;

function renderChat(value: string, overrides: Partial<SessionView> = {}) {
  const selected = session({
    workspace_id: "workspace-1",
    ...overrides,
    capabilities: { accept_task: true, timeline: true, ...overrides.capabilities },
  });
  mocks.pathParams = { sessionId: selected.session_id };
  window.history.pushState({}, "", `/dashboard/chat/${selected.session_id}`);
  mocks.loadedSessions = [selected];
  mocks.sessions.set([selected]);
  mocks.sessionDetail.set({ session: selected, turns: [], queuedMessages: [], events: [] });
  chatDraft.set(value);
  render(SessionChatPage);
  return selected;
}

test.each(["idle", "error", "exited"])(
  "/new opens the current workspace without starting or ending a session in state %s",
  async (state) => {
    renderChat("/new", { state, capabilities: { accept_task: false } });
    await fireEvent.click(await screen.findByRole("button", { name: "New chat" }));
    expect(mocks.navigate).toHaveBeenCalledWith("/chat", { workspace: "workspace-1" });
    expect(get(chatDraft)).toBe("");
    expect(mocks.createSession).not.toHaveBeenCalled();
    expect(mocks.terminateSession).not.toHaveBeenCalled();
    expect(mocks.sendMessage).not.toHaveBeenCalled();
  },
);

test("/exit terminates a busy session once, keeps the page, and waits for reported state", async () => {
  let finish!: () => void;
  mocks.terminateSession.mockImplementationOnce(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const selected = renderChat("/exit", { state: "busy", capabilities: { accept_task: false } });
  const button = await screen.findByRole("button", { name: "Exit" });
  await fireEvent.click(button);
  expect(button).toBeDisabled();
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  expect(mocks.terminateSession).toHaveBeenCalledExactlyOnceWith(selected.session_id);
  finish();
  await waitFor(() => expect(get(chatDraft)).toBe(""));
  expect(mocks.sessionDetail.get()?.session.state).toBe("busy");
  expect(mocks.navigate).not.toHaveBeenCalled();
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test.each(["idle", "busy", "exited"])(
  "/rename <name> updates the title directly in state %s",
  async (state) => {
    let finish!: () => void;
    mocks.updateSessionTitle.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const selected = renderChat(" /rename  项目 planning  ", {
      state,
      capabilities: { accept_task: false },
    });
    const button = await screen.findByRole("button", { name: "Rename" });
    await fireEvent.click(button);
    expect(button).toBeDisabled();
    await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(mocks.updateSessionTitle).toHaveBeenCalledExactlyOnceWith(
      selected.session_id,
      "项目 planning",
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    finish();
    await waitFor(() => expect(get(chatDraft)).toBe(""));
    expect(mocks.sendMessage).not.toHaveBeenCalled();
    expect(mocks.resumeSession).not.toHaveBeenCalled();
  },
);

test("failed /rename preserves the full command for retry", async () => {
  mocks.updateSessionTitle.mockRejectedValueOnce(new Error("Rename failed"));
  const selected = renderChat("/rename New title");
  await fireEvent.click(await screen.findByRole("button", { name: "Rename" }));
  await waitFor(() =>
    expect(mocks.toastError).toHaveBeenCalledWith("Rename failed", expect.anything()),
  );
  expect(get(chatDraft)).toBe("/rename New title");
  await fireEvent.click(screen.getByRole("button", { name: "Rename" }));
  await waitFor(() => expect(get(chatDraft)).toBe(""));
  expect(mocks.updateSessionTitle).toHaveBeenLastCalledWith(selected.session_id, "New title");
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test.each(["/rename", "/rename   "])("/rename requires a nonempty name: %j", async (value) => {
  renderChat(value);
  expect(await screen.findByRole("button", { name: "Rename" })).toBeDisabled();
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  expect(mocks.updateSessionTitle).not.toHaveBeenCalled();
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test("failed /exit preserves the command for retry and shows the error", async () => {
  mocks.terminateSession.mockRejectedValueOnce(new Error("Exit request failed"));
  const selected = renderChat("/exit");
  await fireEvent.click(await screen.findByRole("button", { name: "Exit" }));
  await waitFor(() =>
    expect(mocks.toastError).toHaveBeenCalledWith("Exit request failed", expect.anything()),
  );
  expect(get(chatDraft)).toBe("/exit");
  expect(screen.getByRole("button", { name: "Exit" })).toBeEnabled();
  await fireEvent.click(screen.getByRole("button", { name: "Exit" }));
  await waitFor(() => expect(get(chatDraft)).toBe(""));
  expect(mocks.terminateSession).toHaveBeenLastCalledWith(selected.session_id);
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test.each(["exited", "error"])(
  "/exit is unavailable for an already terminal %s session",
  async (state) => {
    renderChat("/exit", { state });
    expect(await screen.findByRole("button", { name: "Exit" })).toBeDisabled();
    await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(mocks.terminateSession).not.toHaveBeenCalled();
    expect(mocks.resumeSession).not.toHaveBeenCalled();
    expect(mocks.sendMessage).not.toHaveBeenCalled();
  },
);

test.each([
  { command: "/pin", label: "Pin", overrides: {}, called: "pinSession" },
  {
    command: "/pin",
    label: "Unpin",
    overrides: { pinned_at: "2026-05-14T00:00:00Z" },
    called: "unpinSession",
  },
  { command: "/archive", label: "Archive", overrides: {}, called: "archiveSession" },
  {
    command: "/archive",
    label: "Unarchive",
    overrides: { archived_at: "2026-05-14T00:00:00Z" },
    called: "unarchiveSession",
  },
] as const)(
  "$command toggles to $label, keeps the page, and clears the command",
  async ({ command, label, overrides, called }) => {
    const selected = renderChat(command, overrides);
    await fireEvent.click(await screen.findByRole("button", { name: label }));
    await waitFor(() => expect(get(chatDraft)).toBe(""));
    expect(mocks[called]).toHaveBeenCalledExactlyOnceWith(selected.session_id);
    for (const other of [
      "pinSession",
      "unpinSession",
      "archiveSession",
      "unarchiveSession",
    ] as const) {
      if (other !== called) expect(mocks[other]).not.toHaveBeenCalled();
    }
    expect(mocks.navigate).not.toHaveBeenCalled();
    expect(mocks.sendMessage).not.toHaveBeenCalled();
  },
);

test("/pin is unavailable for an archived session", async () => {
  renderChat("/pin", { archived_at: "2026-05-14T00:00:00Z" });
  expect(await screen.findByRole("button", { name: "Pin" })).toBeDisabled();
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  expect(mocks.pinSession).not.toHaveBeenCalled();
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test("failed /archive preserves the command for retry and shows the error", async () => {
  mocks.archiveSession.mockRejectedValueOnce(new Error("Archive failed"));
  renderChat("/archive");
  await fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  await waitFor(() =>
    expect(mocks.toastError).toHaveBeenCalledWith("Archive failed", expect.anything()),
  );
  expect(get(chatDraft)).toBe("/archive");
});

test("chat actions pin and archive the current session without submitting a message", async () => {
  const selected = renderChat("");
  await openChatActions();
  await fireEvent.click(within(await screen.findByRole("menu", { hidden: true })).getByText("Pin"));
  await waitFor(() =>
    expect(mocks.pinSession).toHaveBeenCalledExactlyOnceWith(selected.session_id),
  );
  await openChatActions();
  await fireEvent.click(
    within(await screen.findByRole("menu", { hidden: true })).getByText("Archive"),
  );
  await waitFor(() =>
    expect(mocks.archiveSession).toHaveBeenCalledExactlyOnceWith(selected.session_id),
  );
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test.each([
  ["/exit", "Exit"],
  ["/rename New title", "Rename"],
  ["/pin", "Pin"],
  ["/archive", "Archive"],
])(
  "new chat disables %s and /new clears the prompt while preserving workspace selection",
  async (value, label) => {
    chatDraft.set(value);
    render(NewChatPage);
    expect(await screen.findByRole("button", { name: label })).toBeDisabled();
    await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(mocks.createSession).not.toHaveBeenCalled();
    chatDraft.set("/new");
    await fireEvent.click(await screen.findByRole("button", { name: "New chat" }));
    expect(get(chatDraft)).toBe("");
    expect(mocks.navigate).toHaveBeenCalledWith("/chat", { workspace: "workspace-1" });
    expect(mocks.createSession).not.toHaveBeenCalled();
  },
);

test("file mentions keep their keyboard selection before ordinary message submission", async () => {
  stubAnchoredPopupLayout();
  vi.spyOn(api, "listWorkspaceFilePickerEntries").mockResolvedValue({
    files: [{ path: "src/main.rs", name: "main.rs", kind: "file" }],
    truncated: false,
    warnings: [],
  });
  renderChat("");
  const editor = await screen.findByRole("textbox");
  await userEvent.type(editor, "@src");
  await screen.findByRole("listbox", { name: "File suggestions" });
  await screen.findByRole("option", { name: "@src/main.rs" });
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(mocks.sendMessage).not.toHaveBeenCalled();
  await fireEvent.keyDown(editor, { key: "Enter" });
  await waitFor(() =>
    expect(mocks.sendMessage).toHaveBeenCalledWith(
      "session-1",
      expect.objectContaining({
        input: "@src/main.rs",
      }),
    ),
  );
});

test("new chat hides chat actions while keeping slash commands available", async () => {
  render(NewChatPage);
  await screen.findByRole("textbox");
  expect(screen.queryByRole("button", { name: "Chat actions" })).not.toBeInTheDocument();
  chatDraft.set("/new");
  await fireEvent.click(await screen.findByRole("button", { name: "New chat" }));
  expect(mocks.navigate).toHaveBeenCalledWith("/chat", { workspace: "workspace-1" });
  expect(mocks.createSession).not.toHaveBeenCalled();
});

async function openChatActions() {
  await userEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
}

test("chat actions exits the current session without submitting a message", async () => {
  const selected = renderChat("", { state: "busy" });
  await openChatActions();
  await fireEvent.click(
    within(await screen.findByRole("menu", { hidden: true })).getByText("Exit"),
  );
  await waitFor(() =>
    expect(mocks.terminateSession).toHaveBeenCalledExactlyOnceWith(selected.session_id),
  );
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test("chat actions prepares rename and focuses the input without executing it", async () => {
  const selected = renderChat("");
  await openChatActions();
  await fireEvent.click(
    within(await screen.findByRole("menu", { hidden: true })).getByText("Rename"),
  );
  const editor = screen.getByRole("textbox");
  await waitFor(() => expect(editor).toHaveFocus());
  expect(mocks.updateSessionTitle).not.toHaveBeenCalled();
  await userEvent.keyboard("New title");
  await fireEvent.keyDown(editor, { key: "Enter" });
  await waitFor(() =>
    expect(mocks.updateSessionTitle).toHaveBeenCalledExactlyOnceWith(
      selected.session_id,
      "New title",
    ),
  );
  expect(mocks.sendMessage).not.toHaveBeenCalled();
});

test.each([{ state: "exited" }, { state: "error" }])(
  "chat actions hides unavailable operations: %j",
  async (overrides) => {
    renderChat("", overrides);
    await openChatActions();
    const menu = within(await screen.findByRole("menu", { hidden: true }));
    if (overrides.state) expect(menu.queryByText("Exit")).not.toBeInTheDocument();
    await fireEvent.click(menu.getByText("New chat"));
    expect(mocks.navigate).toHaveBeenCalledWith("/chat", { workspace: "workspace-1" });
    expect(mocks.terminateSession).not.toHaveBeenCalled();
    expect(mocks.sendMessage).not.toHaveBeenCalled();
  },
);

function menuLayout(menu: HTMLElement): string[] {
  return Array.from(
    menu.querySelectorAll(
      '[data-slot="dropdown-menu-item"], [data-slot="dropdown-menu-separator"]',
    ),
    (element) =>
      element.getAttribute("data-slot") === "dropdown-menu-separator"
        ? "---"
        : (element.querySelector(".flex-1")?.textContent?.trim() ?? ""),
  );
}

test("chat actions group session operations with compaction before exit last", async () => {
  renderChat("", { capabilities: { manual_compaction: true } });
  await openChatActions();
  const menu = await screen.findByRole("menu", { hidden: true });
  expect(menuLayout(menu)).toEqual([
    "New chat",
    "---",
    "Rename",
    "Pin",
    "Archive",
    "---",
    "Compact context",
    "---",
    "Exit",
  ]);
  expect(
    within(menu).getByText("Exit").closest('[data-slot="dropdown-menu-item"]'),
  ).toHaveAttribute("data-variant", "destructive");
});

test("chat actions drop empty groups without leaving extra separators", async () => {
  renderChat("", { state: "exited", archived_at: "2026-05-14T00:00:00Z" });
  await openChatActions();
  expect(menuLayout(await screen.findByRole("menu", { hidden: true }))).toEqual([
    "New chat",
    "---",
    "Rename",
    "Unarchive",
  ]);
});

test("a model fact refreshes session metadata even when native history is available", async () => {
  const selected = renderChat("", { model: "model-a" });
  await screen.findByRole("textbox");
  await waitFor(() => expect(mocks.dashboardEventListeners.size).toBeGreaterThan(0));
  mocks.loadSessionDetail.mockImplementationOnce(async () => {
    mocks.sessionDetail.set({
      session: { ...selected, model: "model-b" },
      turns: [],
      queuedMessages: [],
      events: [],
    });
    return null;
  });
  for (const listener of mocks.dashboardEventListeners)
    listener({
      kind: "session_event",
      event: {
        session_id: selected.session_id,
        type: "session.model_updated",
        payload: { model: "model-b" },
      },
    });
  expect(
    await screen.findByRole("button", { name: /Session details:.*model-b/ }),
  ).toBeInTheDocument();
});
