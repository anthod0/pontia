import * as haptic from "$lib/mobile/haptic";
import MarkedMessage, { type Mark } from "../../src/components/bots/MarkedMessage.svelte";
import * as shell from "$lib/hooks/shellMode.svelte";
import { toast } from "svelte-sonner";
import Toaster from "$lib/components/ui/sonner/sonner.svelte";
import { createSessionList } from "../../src/features/sessions/sessionList.svelte";
import { toggleSession } from "../../src/views/mobile/sessions/sessionActions";
import type { DeviceRuntime } from "../../src/device/runtime";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import MobileSwipeRow from "$lib/mobile/MobileSwipeRow.svelte";
import GitChangeRow from "../../src/components/chat/git/GitChangeRow.svelte";
import MobileSessionRow from "../../src/views/mobile/sessions/MobileSessionRow.svelte";
import MobileWorkspacesSettings from "../../src/views/mobile/settings/MobileWorkspacesSettings.svelte";
import { session } from "../pages/chat/fixtures";

const rename = vi.fn();
vi.mock("../../src/shell/mobile/header", () => ({
  useMobileHeader: () => ({ action: { set: vi.fn() } }),
}));
vi.mock("../../src/features/settings/workspaceBrowser.svelte", () => ({
  createWorkspaceBrowser: () => ({
    view: "active",
    workspaceRoots: [],
    canOpenWorkspace: () => true,
    activeWorkspaces: [{ workspace_id: "one", name: "Project", canonical_path: "/project" }],
    startRenamingWorkspace: rename,
    get renameWorkspaceDialogOpen() {
      return false;
    },
  }),
}));

function gesture(button: HTMLElement) {
  const surface = button.closest<HTMLElement>(".touch-pan-y")!;
  Object.defineProperty(surface, "setPointerCapture", { value: vi.fn(), configurable: true });
  function send(type: string, x: number, y = 0, time = 0) {
    const event = new PointerEvent(type, {
      pointerId: 1,
      isPrimary: true,
      pointerType: "touch",
      clientX: x,
      clientY: y,
      bubbles: true,
    });
    Object.defineProperty(event, "timeStamp", { value: time });
    return fireEvent(button, event);
  }
  return {
    surface,
    send,
    async swipe(distance: number, duration = 400) {
      await send("pointerdown", 260);
      await send("pointermove", 260 - distance);
      await send("pointerup", 260 - distance, 0, duration);
    },
  };
}

const actions = createRawSnippet(() => ({ render: () => "<button>Action</button>" }));
function mount(name = "Row", onhold = vi.fn()) {
  const children = createRawSnippet(() => ({ render: () => `<button>${name}</button>` }));
  render(MobileSwipeRow, { width: 100, children, actions, onhold });
  return gesture(screen.getByText(name));
}

test("locks only beyond 8px with horizontal dominance and tracks the pointer until cancel", async () => {
  const { send, surface } = mount();
  await send("pointerdown", 100);
  await send("pointermove", 92);
  expect(surface.setPointerCapture).not.toHaveBeenCalled();
  await send("pointermove", 91, 8);
  expect(surface.style.transform).toBe("translateX(-9px)");
  await send("pointercancel", 91);
  expect(surface.style.transform).toBe("translateX(0px)");
  for (const [x, y] of [
    [24, 0],
    [100, 10],
    [100, 20],
  ]) {
    await send("pointerdown", x);
    await send("pointermove", x - 10, y);
    await send("pointermove", 0);
    await send("pointerup", 0);
    expect(screen.queryByText("Action")).toBeNull();
  }
  const button = screen.getByText("Row");
  button.style.overflowX = "auto";
  Object.defineProperty(button, "scrollWidth", { value: 200 });
  await send("pointerdown", 100);
  await send("pointermove", 10);
  expect(surface.setPointerCapture).toHaveBeenCalledTimes(1);
});

test("snaps back on short drags, opens on flick or distance and closes on another row, scroll or click", async () => {
  const first = mount("First"),
    second = mount("Second");
  await first.swipe(30);
  expect(screen.queryByText("Action")).toBeNull();
  await first.swipe(30, 40);
  await fireEvent.click(screen.getByText("First"));
  expect(screen.getByText("Action")).toBeInTheDocument();
  await second.swipe(60);
  expect(first.surface.style.transform).toBe("translateX(0px)");
  expect(screen.getByText("Action")).toBeInTheDocument();
  await fireEvent.scroll(document.body);
  expect(screen.queryByText("Action")).toBeNull();
  await first.swipe(80);
  await fireEvent.click(document.body);
  expect(screen.queryByText("Action")).toBeNull();
});

test("long press opens the menu once and a tap on an open row closes it", async () => {
  vi.useFakeTimers();
  try {
    const hold = vi.fn();
    const { send, swipe } = mount("Row", hold);
    const row = screen.getByText("Row");
    const click = vi.fn();
    row.addEventListener("click", click);
    await send("pointerdown", 100);
    vi.advanceTimersByTime(500);
    await send("pointerup", 100);
    await fireEvent.click(row);
    expect(hold).toHaveBeenCalledOnce();
    await swipe(80);
    await send("pointerdown", 100);
    await send("pointerup", 100);
    await fireEvent.click(row);
    expect(screen.queryByText("Action")).toBeNull();
    expect(click).not.toHaveBeenCalled();
    await fireEvent.click(row);
    expect(click).toHaveBeenCalledOnce();
  } finally {
    vi.useRealTimers();
  }
});

function sessionGesture(view = session(), busy = false, width = 320) {
  const api = {
    pinSession: vi.fn(),
    unpinSession: vi.fn(),
    archiveSession: vi.fn(),
    unarchiveSession: vi.fn(),
  };
  const sessions = createSessionList({
    sessions: api,
    sessionOverview: { createSessionOverviewQuery: () => ({}) },
  } as unknown as DeviceRuntime);
  const menu = vi.fn();
  const { container } = render(MobileSessionRow, {
    session: view,
    busy,
    menu,
    pin: () => toggleSession(sessions, view, "pin"),
    archive: () => toggleSession(sessions, view, "archive"),
    contextMenu: actions,
  });
  const row = gesture(container.querySelector("button")!);
  Object.defineProperty(row.surface, "clientWidth", { value: width });
  return { ...row, api, menu };
}

afterEach(() => {
  vi.restoreAllMocks();
  toast.dismiss();
});

const timestamp = "2026-05-14T00:00:00Z";
test.each([
  [-64, {}, "Pin", "pinSession", "Session pinned", "unpinSession"],
  [-64, { pinned_at: timestamp }, "Unpin", "unpinSession", "Session unpinned", "pinSession"],
  [64, {}, "Archive", "archiveSession", "Session archived", "unarchiveSession"],
  [
    64,
    { archived_at: timestamp },
    "Unarchive",
    "unarchiveSession",
    "Session unarchived",
    "archiveSession",
  ],
  [
    64,
    { pinned_at: timestamp },
    "Archive",
    "archiveSession",
    "Session archived",
    "unarchiveSession",
  ],
] as const)(
  "session swipe commits %s %j on release and Undo restores state",
  async (dx, state, label, action, message, undo) => {
    render(Toaster);
    const { api, send, surface } = sessionGesture(session(state));
    await send("pointerdown", 160);
    await send("pointermove", 160 + dx);
    expect(surface.style.transform).toBe(`translateX(${dx}px)`);
    expect(screen.getByText(label)).toBeInTheDocument();
    expect(api[action]).not.toHaveBeenCalled();
    await send("pointerup", 160 + dx);
    expect(surface.style.transform).toBe("translateX(0px)");
    expect(api[action]).toHaveBeenCalledExactlyOnceWith("session-1");
    expect(await screen.findByText(message)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    expect(api[undo]).toHaveBeenCalledExactlyOnceWith("session-1");
    if (action === "archiveSession" && "pinned_at" in state) {
      expect(api.unarchiveSession).toHaveBeenCalledBefore(api.pinSession);
      expect(api.pinSession).toHaveBeenCalledExactlyOnceWith("session-1");
    }
  },
);

test("wide session rows trigger at 72px and resist further dragging", async () => {
  const { api, send, surface } = sessionGesture(session(), false, 420);
  await send("pointerdown", 100);
  await send("pointermove", 172);
  expect(surface.style.transform).toBe("translateX(72px)");
  await send("pointermove", 212);
  expect(surface.style.transform).toBe("translateX(82px)");
  await send("pointermove", 340);
  expect(surface.style.transform).toBe("translateX(96px)");
  await send("pointerup", 172);
  expect(api.archiveSession).toHaveBeenCalledOnce();
});

test("session drag springs back below threshold, on reversal and on cancel", async () => {
  const { api, send, surface } = sessionGesture();
  await send("pointerdown", 160);
  await send("pointermove", 168);
  expect(surface.setPointerCapture).not.toHaveBeenCalled();
  await send("pointermove", 280);
  await send("pointermove", 223);
  await send("pointerup", 223);
  expect(surface.style.transform).toBe("translateX(0px)");
  await send("pointerdown", 160);
  await send("pointermove", 40);
  await send("pointercancel", 40);
  expect(surface.style.transform).toBe("translateX(0px)");
  expect(api.pinSession).not.toHaveBeenCalled();
  expect(api.archiveSession).not.toHaveBeenCalled();
});

test("session swipe vibrates once per threshold crossing", async () => {
  const vibrate = vi.fn();
  vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { vibrate }));
  try {
    const { send } = sessionGesture();
    await send("pointerdown", 160);
    await send("pointermove", 223);
    expect(vibrate).not.toHaveBeenCalled();
    await send("pointermove", 224);
    await send("pointermove", 285);
    expect(vibrate).toHaveBeenCalledExactlyOnceWith(10);
    await send("pointermove", 200);
    await send("pointermove", 60);
    expect(vibrate).toHaveBeenCalledTimes(2);
    await send("pointercancel", 60);
  } finally {
    vi.unstubAllGlobals();
  }
});

test("session swipe leaves both screen edges and vertical scrolling alone", async () => {
  const { send, surface } = sessionGesture();
  for (const [x, y] of [
    [39, 0],
    [window.innerWidth - 39, 0],
    [160, 14],
  ]) {
    await send("pointerdown", x);
    await send("pointermove", x + 10, y);
    await send("pointermove", x + 120);
    await send("pointerup", x + 120);
  }
  expect(surface.setPointerCapture).not.toHaveBeenCalled();
});

test("session long press keeps the menu and busy rows ignore swipes", async () => {
  vi.useFakeTimers();
  try {
    const { send, menu, api, swipe } = sessionGesture(session(), true);
    await send("pointerdown", 160);
    vi.advanceTimersByTime(500);
    await send("pointerup", 160);
    expect(menu).toHaveBeenCalledOnce();
    await swipe(130);
    expect(api.pinSession).not.toHaveBeenCalled();
    expect(api.archiveSession).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});

test("active workspace swipe exposes rename and deactivate", async () => {
  render(MobileWorkspacesSettings);
  await gesture(screen.getByText("Project")).swipe(110);
  expect(screen.getByText("Deactivate")).toBeInTheDocument();
  await fireEvent.click(screen.getByText("Rename workspace"));
  expect(rename).toHaveBeenCalledWith(expect.objectContaining({ workspace_id: "one" }));
});

test.each(["staged", "unstaged"] as const)(
  "Git %s stays open after a deep swipe and waits for a button tap",
  async (group) => {
    const onstage = vi.fn(),
      ondiscard = vi.fn(),
      onopen = vi.fn();
    render(GitChangeRow, {
      file: { group, path: "notes.txt", status: "M", binary: false, additions: 1, deletions: 0 },
      label: "notes",
      touch: true,
      busy: false,
      selected: false,
      onopen,
      onsheet: vi.fn(),
      onstage,
      ondiscard,
    });
    const button = screen.getByLabelText("notes");
    const { swipe, surface } = gesture(button);
    const action = group === "staged" ? "Unstage" : "Stage";
    await swipe(240);
    await fireEvent.click(button);
    expect(surface.style.transform).toBe(
      group === "staged" ? "translateX(-68px)" : "translateX(-136px)",
    );
    expect(onopen).not.toHaveBeenCalled();
    expect(onstage).not.toHaveBeenCalled();
    expect(ondiscard).not.toHaveBeenCalled();
    expect(!!screen.queryByText("Discard")).toBe(group === "unstaged");
    await fireEvent.click(screen.getByText(action));
    expect(onstage).toHaveBeenCalledOnce();
    expect(ondiscard).not.toHaveBeenCalled();
    expect(screen.queryByText(action)).toBeNull();

    if (group === "unstaged") {
      await swipe(240);
      await fireEvent.click(screen.getByText("Discard"));
      expect(ondiscard).toHaveBeenCalledOnce();
      expect(onstage).toHaveBeenCalledOnce();
    }
  },
);

function markedGesture(mark: Mark, overview = true) {
  vi.spyOn(shell, "isMobileShell").mockReturnValue(true);
  const onstate = vi.fn(),
    onjump = vi.fn(),
    onreply = vi.fn(),
    onremovebookmark = vi.fn();
  render(MarkedMessage, {
    bot: {
      bot_id: "atlas",
      name: "Atlas",
      avatar_color: "blue",
      avatar_shape: "classic",
      client_type: "pi",
      client_key: "default",
      model: "test",
      description: null,
      reasoning_effort: null,
    },
    item: {
      id: "note",
      kind: "bot_reply",
      content: "Review changes",
      status: "normal",
      created_at: timestamp,
      todo: mark === "resolved" ? { state: "done", by: "user", at: timestamp } : null,
    },
    mark,
    overview,
    onstate,
    onjump,
    onreply,
    oncontext: vi.fn(),
    onquote: vi.fn(),
    onremovebookmark: overview ? undefined : onremovebookmark,
  });
  const header = screen.getByText("Review changes");
  const drag = gesture(header);
  const row = drag.surface.parentElement!;
  Object.defineProperty(row, "clientWidth", { value: 350 });
  return { ...drag, header, row, onstate, onjump, onreply, onremovebookmark };
}

test.each([
  ["todo", "Mark done"],
  ["resolved", "Reopen"],
  ["bookmark", "Remove bookmark"],
] as const)(
  "mobile %s reveals actions and commits only a full swipe on release",
  async (mark, label) => {
    const { swipe, send, row, surface, onstate, header } = markedGesture(mark);
    await swipe(65);
    expect(surface.style.transform).toBe("translateX(-152px)");
    await fireEvent.click(header);
    expect(header.closest("button")).toHaveAttribute("aria-expanded", "false");
    const action = row.querySelector("button")!;
    expect(action).toHaveTextContent("Show");
    expect(action.nextElementSibling).toHaveTextContent(label);
    await fireEvent.scroll(document.body);
    await send("pointerdown", 260);
    await send("pointermove", 30);
    expect(surface.style.transform).toBe("translateX(-350px)");
    expect(onstate).not.toHaveBeenCalled();
    await send("pointermove", 225);
    await send("pointerup", 225, 0, 400);
    expect(onstate).not.toHaveBeenCalled();
    await swipe(230);
    expect(onstate).toHaveBeenCalledOnce();
  },
);

test("expanded messages keep their content and reply interactions", async () => {
  const { header, swipe, onstate, onreply, surface } = markedGesture("todo");
  header.closest("article")!.scrollIntoView = vi.fn();
  await fireEvent.click(header);
  await swipe(230);
  expect(surface.style.transform).toBe("");
  expect(onstate).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByText("Reply"));
  expect(onreply).toHaveBeenCalledOnce();
});

test("panel bookmark swipe removes the bookmark without changing its todo", async () => {
  const { swipe, onstate, onremovebookmark, onjump, row } = markedGesture("bookmark", false);
  await swipe(90);
  await fireEvent.click(row.querySelector("button")!);
  expect(onjump).toHaveBeenCalledOnce();
  await swipe(90);
  await fireEvent.click(screen.getByText("Remove bookmark"));
  expect(onremovebookmark).toHaveBeenCalledOnce();
  expect(onstate).not.toHaveBeenCalled();
});

test("a vertical scroll or cancelled full swipe never changes a message", async () => {
  const { send, surface, onstate } = markedGesture("todo");
  await send("pointerdown", 280);
  await send("pointermove", 270, 25);
  await send("pointermove", 30, 40);
  await send("pointerup", 30, 40);
  expect(surface.setPointerCapture).not.toHaveBeenCalled();
  const feedback = vi.spyOn(haptic, "tapFeedback");
  await send("pointerdown", 280);
  await send("pointermove", 70);
  expect(feedback).not.toHaveBeenCalled();
  await send("pointermove", 60);
  await send("pointermove", 50);
  expect(feedback).toHaveBeenCalledOnce();
  await send("pointercancel", 50);
  await send("pointerup", 50);
  expect(onstate).not.toHaveBeenCalled();
  expect(surface.style.transform).toBe("translateX(0px)");
});
