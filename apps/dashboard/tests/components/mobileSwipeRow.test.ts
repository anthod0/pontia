import { fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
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
  Object.defineProperty(surface.parentElement!, "clientWidth", { value: 320, configurable: true });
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

test("session swipe exposes pin and archive without committing on full swipe", async () => {
  const pin = vi.fn(),
    archive = vi.fn();
  const { container } = render(MobileSessionRow, {
    session: session(),
    busy: false,
    menu: vi.fn(),
    pin,
    archive,
    contextMenu: actions,
  });
  await gesture(container.querySelector("button")!).swipe(240);
  expect(archive).not.toHaveBeenCalled();
  expect(screen.getByText("Archive")).toBeInTheDocument();
  await fireEvent.click(screen.getByText("Pin"));
  expect(pin).toHaveBeenCalledOnce();
  expect(screen.queryByText("Archive")).toBeNull();
});

test("active workspace swipe exposes rename and deactivate", async () => {
  render(MobileWorkspacesSettings);
  await gesture(screen.getByText("Project")).swipe(110);
  expect(screen.getByText("Deactivate")).toBeInTheDocument();
  await fireEvent.click(screen.getByText("Rename workspace"));
  expect(rename).toHaveBeenCalledWith(expect.objectContaining({ workspace_id: "one" }));
});

test.each(["staged", "unstaged"] as const)(
  "Git %s only commits the reversible action past 60%%",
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
    const { swipe } = gesture(button);
    await swipe(192);
    expect(onstage).not.toHaveBeenCalled();
    expect(screen.getByText(group === "staged" ? "Unstage" : "Stage")).toBeInTheDocument();
    await swipe(193);
    await fireEvent.click(button);
    expect(onstage).toHaveBeenCalledOnce();
    expect(ondiscard).not.toHaveBeenCalled();
    expect(onopen).not.toHaveBeenCalled();
  },
);
