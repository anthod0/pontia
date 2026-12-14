import { avatarColors, avatarShapes } from "../../src/components/bots/avatar";
import MobileMessageComposer from "../../src/views/mobile/chat/MobileMessageComposer.svelte";
import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import type { ChatCommand } from "../../src/lib/chatCommands";
import { stubAnchoredPopupLayout } from "./anchoredPopup";
import { stubWrappedComposer } from "./wrappedComposer";

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
  stubAnchoredPopupLayout();
});

afterEach(() => vi.restoreAllMocks());

function commands(): ChatCommand[] {
  return [
    { name: "/new", description: "Start a new chat", run: vi.fn() },
    { name: "/exit", description: "End the session", run: vi.fn() },
  ];
}

test.each([
  [{ key: "Enter" }, "immediate"],
  [{ key: "Tab" }, "queue"],
  [{ key: "Enter", altKey: true }, "queue"],
])("submits using the delivery policy selected by %j", async (shortcut, policy) => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "Continue the task", onSubmit });
  await fireEvent.keyDown(screen.getByRole("textbox"), shortcut);
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("Continue the task", policy);
});

test("does not show a tooltip for the ordinary send action", async () => {
  const user = userEvent.setup();
  render(MessageComposer, { value: "Continue the task", onSubmit: vi.fn() });

  await user.hover(screen.getByRole("button", { name: "Send" }));

  expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
});

test("empty input and Shift+Tab retain keyboard focus navigation", async () => {
  const onSubmit = vi.fn();
  const component = render(MessageComposer, { value: "", onSubmit });
  const editor = screen.getByRole("textbox");
  expect(await fireEvent.keyDown(editor, { key: "Tab" })).toBe(true);
  await component.rerender({ value: "Continue the task" });
  expect(await fireEvent.keyDown(editor, { key: "Tab", shiftKey: true })).toBe(true);
  expect(onSubmit).not.toHaveBeenCalled();
});

test("Alt+Enter queues text ending in a backslash without changing its content", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "Keep this \\", onSubmit });
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter", altKey: true });
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("Keep this \\", "queue");
});

test("backslash plus Enter inserts a newline instead of submitting", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { props: { value: "", onSubmit } });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "first line\\");

  expect(await fireEvent.keyDown(editor, { key: "Enter" })).toBe(false);

  await waitFor(() =>
    expect(editor.querySelector("br:not(.ProseMirror-trailingBreak)")).toBeInTheDocument(),
  );
  expect(editor).toHaveTextContent("first line");
  expect(onSubmit).not.toHaveBeenCalled();
});

test("selects slash commands with arrow keys, completes with Tab, and executes with Enter", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", commands: items, onSubmit });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "/");
  expect(await screen.findByRole("listbox", { name: "Chat commands" })).toBeInTheDocument();
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  expect(screen.getByRole("option", { name: /\/exit/ })).toHaveAttribute("aria-selected", "true");
  await fireEvent.keyDown(editor, { key: "Tab" });
  await waitFor(() => expect(editor).toHaveTextContent("/exit"));
  expect(items[1].run).not.toHaveBeenCalled();
  expect(editor).toHaveFocus();
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(items[1].run).toHaveBeenCalledOnce();
  expect(onSubmit).not.toHaveBeenCalled();
});

test.each(["Enter", "Tab"])(
  "selects a filtered topic with %s and clears the query",
  async (key) => {
    const onSelectTopic = vi.fn();
    const onSubmit = vi.fn();
    render(MessageComposer, {
      value: "",
      topics: [
        { id: "one", title: "Design review", color: "blue" },
        { id: "two", title: "Release review", color: "green" },
        { id: "three", title: "Other", color: "blue" },
      ],
      onSelectTopic,
      onSubmit,
    });
    const editor = screen.getByRole("textbox");
    await userEvent.type(editor, "#");
    expect(await screen.findByRole("option", { name: "Other" })).toBeInTheDocument();
    await userEvent.keyboard("REVIEW");
    await screen.findByRole("option", { name: "Design review" });
    expect(screen.getAllByRole("option")).toHaveLength(2);
    await fireEvent.keyDown(editor, { key: "ArrowDown" });
    await fireEvent.keyDown(editor, { key });
    expect(onSelectTopic).toHaveBeenCalledExactlyOnceWith("two");
    expect(editor.textContent).toBe("");
    expect(onSubmit).not.toHaveBeenCalled();
  },
);

test.each(["draft", "draft ", " ", "draft{Shift>}{Enter}{/Shift}"])(
  "keeps a hash after %j in the message body",
  async (prefix) => {
    const onSubmit = vi.fn();
    render(MessageComposer, {
      value: "",
      topics: [{ id: "one", title: "Review", color: "blue" }],
      onSubmit,
    });
    const editor = screen.getByRole("textbox");
    await userEvent.type(editor, prefix + "#Review");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await fireEvent.keyDown(editor, { key: "Enter" });
    expect(onSubmit).toHaveBeenCalledOnce();
  },
);

test("discovers and executes concrete reasoning effort commands", async () => {
  const runLow = vi.fn();
  const runHigh = vi.fn();
  render(MessageComposer, {
    value: "",
    commands: [
      { name: "/reasoning low", description: "Fast", run: runLow },
      { name: "/reasoning high", description: "Deep", run: runHigh },
    ],
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "/reasoning");

  await fireEvent.click(await screen.findByRole("option", { name: /\/reasoning high.*Deep/ }));

  expect(editor).toHaveTextContent("/reasoning high");
  expect(runHigh).toHaveBeenCalledOnce();
  expect(runLow).not.toHaveBeenCalled();
});

test("Escape dismisses suggestions and a complete command still runs from the submit button", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", commands: items, submitDisabled: true, onSubmit });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "/new");
  await screen.findByRole("listbox");
  await fireEvent.keyDown(editor, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
  await fireEvent.keyUp(editor, { key: "Escape" });
  expect(await fireEvent.keyDown(editor, { key: "Tab" })).toBe(true);
  expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "New chat" }));
  expect(items[0].run).toHaveBeenCalledOnce();
  expect(onSubmit).not.toHaveBeenCalled();
});

test("a slash command draft remains focusable and editable after switching away and back", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  const first = render(MessageComposer, { value: "", commands: items, onSubmit });
  await userEvent.type(screen.getByRole("textbox"), "/new");
  await screen.findByRole("listbox", { name: "Chat commands" });
  await first.unmount();

  const other = render(MessageComposer, { value: "", commands: items, onSubmit });
  await userEvent.click(screen.getByRole("textbox"));
  await other.unmount();

  render(MessageComposer, { value: "/new", commands: items, onSubmit });
  const editor = screen.getByRole("textbox");
  await fireEvent.focus(editor);
  await screen.findByRole("listbox", { name: "Chat commands" });
  await userEvent.click(editor);

  await waitFor(() => expect(editor).toHaveFocus());
  await userEvent.keyboard(" details");
  expect(editor).toHaveTextContent("/new");
  expect(editor).toHaveTextContent("details");
  expect(items[0].run).not.toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
});

test("selecting text closes command suggestions without consuming Tab or executing a command", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", commands: items, onSubmit });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "/ne");
  await screen.findByRole("listbox", { name: "Chat commands" });

  await fireEvent.keyDown(editor, { key: "a", ctrlKey: true });

  await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
  expect(await fireEvent.keyDown(editor, { key: "Tab" })).toBe(true);
  expect(editor).toHaveTextContent("/ne");
  for (const item of items) expect(item.run).not.toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
});

test("moving the cursor out of the command end closes suggestions and returning restores them", async () => {
  render(MessageComposer, { value: "", commands: commands(), onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "/ne");
  await screen.findByRole("listbox", { name: "Chat commands" });

  const text = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT).nextNode()!;
  document.getSelection()!.collapse(text, 1);
  await fireEvent(document, new Event("selectionchange"));

  await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
  expect(await fireEvent.keyDown(editor, { key: "Tab" })).toBe(true);
  const end = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT).nextNode()!;
  document.getSelection()!.collapse(end, end.textContent!.length);
  await fireEvent(document, new Event("selectionchange"));
  expect(await screen.findByRole("option", { name: /\/new/ })).toBeInTheDocument();
});

test.each(["Enter", "Tab", "click"])(
  "selecting /rename with %s completes the command before accepting a name",
  async (selection) => {
    const run = vi.fn();
    const onSubmit = vi.fn();
    render(MessageComposer, {
      value: "",
      commands: [{ name: "/rename", description: "Rename the session", run }],
      onSubmit,
    });
    const editor = screen.getByRole("textbox");
    await userEvent.type(editor, "/ren");
    const option = await screen.findByRole("option", { name: /\/rename <name>/ });
    if (selection === "click") await fireEvent.click(option);
    else await fireEvent.keyDown(editor, { key: selection });
    await waitFor(() => expect(editor).toHaveTextContent("/rename"));
    expect(screen.getByRole("button", { name: "Rename" })).toBeDisabled();
    expect(run).not.toHaveBeenCalled();
    await userEvent.type(editor, "Project planning");
    await fireEvent.keyDown(editor, { key: "Enter" });
    expect(run).toHaveBeenCalledExactlyOnceWith("Project planning");
    expect(onSubmit).not.toHaveBeenCalled();
  },
);

test("disabled commands cannot run or become ordinary messages", async () => {
  const items = commands();
  items[1].disabledReason = "No current session";
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "/exit", commands: items, onSubmit });
  const editor = screen.getByRole("textbox");
  await fireEvent.focus(editor);
  expect(await screen.findByRole("option", { name: /\/exit/ })).toBeDisabled();
  await fireEvent.keyDown(editor, { key: "Enter" });
  await fireEvent.keyDown(editor, { key: "Escape" });
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(screen.getByRole("button", { name: "Exit" })).toBeDisabled();
  expect(items[1].run).not.toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
});

test.each(["/unknown", "/new details", "Explain /exit", "/new\n/exit", "/tmp/project"])(
  "sends %j as ordinary text",
  async (value) => {
    const items = commands();
    const onSubmit = vi.fn();
    render(MessageComposer, { value, commands: items, onSubmit });
    const editor = screen.getByRole("textbox");
    await fireEvent.focus(editor);
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await fireEvent.keyDown(editor, { key: "Enter" });
    expect(onSubmit).toHaveBeenCalledOnce();
    for (const item of items) expect(item.run).not.toHaveBeenCalled();
  },
);

test("does not execute a command while confirming IME input or inserting a newline", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "/exit", commands: items, onSubmit });
  const editor = screen.getByRole("textbox");
  await fireEvent.focus(editor);
  await fireEvent.keyDown(editor, { key: "Enter", isComposing: true });
  await fireEvent.keyDown(editor, { key: "Enter", shiftKey: true });
  expect(items[1].run).not.toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
});

test("a topic draft offers expansion only after the input wraps", async () => {
  const wrap = stubWrappedComposer();
  render(MessageComposer, {
    value: "Review the release notes",
    topicTitle: "December release",
    fullscreen: true,
    onSubmit: vi.fn(),
  });

  const expand = { name: "Expand message composer" };
  expect(screen.queryByRole("button", expand)).not.toBeInTheDocument();
  wrap();
  await fireEvent.click(await screen.findByRole("button", expand));
  expect(await screen.findByRole("dialog")).toBeInTheDocument();
});

test("executes a selected command in the fullscreen composer and closes the dialog", async () => {
  const items = commands();
  const onSubmit = vi.fn();
  const wrap = stubWrappedComposer();
  render(MessageComposer, { value: "/", commands: items, fullscreen: true, onSubmit });
  wrap();
  await fireEvent.click(await screen.findByRole("button", { name: "Expand message composer" }));
  await screen.findByRole("dialog");
  const option = await screen.findByRole("option", { name: /\/exit/ });
  await fireEvent.click(option);
  expect(items[1].run).toHaveBeenCalledOnce();
  expect(onSubmit).not.toHaveBeenCalled();
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});

test("an unknown slash command does not consume Escape in the fullscreen composer", async () => {
  const wrap = stubWrappedComposer();
  render(MessageComposer, {
    value: "/unknown",
    commands: commands(),
    fullscreen: true,
    onSubmit: vi.fn(),
  });
  wrap();
  await fireEvent.click(await screen.findByRole("button", { name: "Expand message composer" }));
  const dialog = await screen.findByRole("dialog");

  await fireEvent.keyDown(dialog.querySelector('[role="textbox"]')!, { key: "Escape" });

  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});

test("chat actions use fixed groups regardless of command order and skip unavailable groups", async () => {
  const run = vi.fn();
  render(MessageComposer, {
    value: "",
    onSubmit: vi.fn(),
    commands: [
      { name: "/exit", description: "End", run },
      { name: "/compact", description: "Compact", disabledReason: "Busy", run },
      { name: "/archive", description: "Archive", run },
      { name: "/rename", description: "Rename", run },
      { name: "/new", description: "New", run },
      { name: "/pin", description: "Pin", run },
    ],
  });
  await userEvent.click(screen.getByRole("button", { name: "Chat actions" }));
  const menu = await screen.findByRole("menu", { hidden: true });
  const layout = Array.from(
    menu.querySelectorAll(
      '[data-slot="dropdown-menu-item"], [data-slot="dropdown-menu-separator"]',
    ),
    (element) =>
      element.getAttribute("data-slot") === "dropdown-menu-separator"
        ? "---"
        : element.querySelector(".font-mono")?.textContent,
  );
  expect(layout).toEqual(["/new", "---", "/rename", "/pin", "/archive", "---", "/exit"]);
});

test("recalls sent input across remounts and restores the current draft", async () => {
  const first = render(MessageComposer, { value: "older", onSubmit: vi.fn() });
  const box = screen.getByRole("textbox");
  await fireEvent.keyDown(box, { key: "Enter" });
  await first.rerender({ value: "unfinished" });
  await fireEvent.blur(box);
  await first.rerender({ value: "submitted" });
  await fireEvent.keyDown(box, { key: "Enter" });
  await first.unmount();

  render(MessageComposer, { value: "current draft", onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  for (const [key, expected] of [
    ["ArrowUp", "submitted"],
    ["ArrowUp", "older"],
    ["ArrowDown", "submitted"],
    ["ArrowDown", "current draft"],
  ]) {
    await fireEvent.keyDown(editor, { key });
    expect(editor.textContent).toBe(expected);
  }
  expect(await fireEvent.keyDown(editor, { key: "ArrowDown" })).toBe(true);
});

test("a rejected message keeps its blurred draft and does not enter sent history", async () => {
  const first = render(MessageComposer, {
    value: "blurred",
    onSubmit: vi.fn().mockResolvedValue(false),
  });
  await fireEvent.blur(screen.getByRole("textbox"));
  await first.rerender({ value: "failed" });
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  await first.unmount();
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  expect(editor.textContent).toBe("blurred");
});

test("requires a plain arrow at the outer line", async () => {
  vi.restoreAllMocks();
  const component = render(MessageComposer, {
    value: "older\nmessage",
    commands: commands(),
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  await fireEvent.keyDown(editor, { key: "Enter" });
  await component.rerender({ value: "first\nlast" });
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  expect(editor.textContent).toBe("firstlast");
  await component.rerender({ value: "current" });
  for (const modifier of ["ctrlKey", "metaKey", "altKey", "shiftKey", "isComposing"]) {
    await fireEvent.keyDown(editor, { key: "ArrowUp", [modifier]: true });
    expect(editor.textContent).toBe("current");
  }
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  expect(editor.textContent).toBe("oldermessage");
  const selection = window.getSelection()!;
  editor.focus();
  selection.collapse(editor.querySelector("p")!.firstChild, 1);
  document.dispatchEvent(new Event("selectionchange"));
  await fireEvent.keyDown(editor, { key: "ArrowDown" });
  expect(editor.textContent).toBe("oldermessage");
  selection.collapse(editor.querySelector("p")!.lastChild, 1);
  document.dispatchEvent(new Event("selectionchange"));
  await fireEvent.keyDown(editor, { key: "ArrowDown" });
  expect(editor.textContent).toBe("current");
});

test("an open command list takes priority over history", async () => {
  const component = render(MessageComposer, {
    value: "history",
    commands: commands(),
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  await fireEvent.keyDown(editor, { key: "Enter" });
  editor.focus();
  await component.rerender({ value: "/" });
  await screen.findByRole("listbox");
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  expect(editor.textContent).toBe("/");
  expect(screen.getByRole("option", { name: /\/exit/ })).toHaveAttribute("aria-selected", "true");
});

test("finishing a send preserves a newer draft blurred while awaiting delivery", async () => {
  const sending = Promise.withResolvers<boolean>();
  const first = render(MessageComposer, { value: "first", onSubmit: () => sending.promise });
  const editor = screen.getByRole("textbox");
  await fireEvent.keyDown(editor, { key: "Enter" });
  await first.rerender({ value: "next" });
  await fireEvent.blur(editor);
  sending.resolve(true);
  await sending.promise;
  await first.unmount();
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  const next = screen.getByRole("textbox");
  await fireEvent.keyDown(next, { key: "ArrowUp" });
  expect(next.textContent).toBe("next");
  await fireEvent.keyDown(next, { key: "ArrowUp" });
  expect(next.textContent).toBe("first");
});

test("selects an exact topic ahead of partial matches and trims the title", async () => {
  const onSelectTopic = vi.fn();
  const onCreateTopic = vi.fn();
  render(MessageComposer, {
    value: "",
    topics: [
      { id: "partial", title: "Fix login bug", color: "blue" },
      { id: "exact", title: "Fix login", color: "green" },
    ],
    onCreateTopic,
    onSelectTopic,
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "#  fix LOGIN  ");
  expect(screen.getAllByRole("option")).toHaveLength(2);
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSelectTopic).toHaveBeenCalledExactlyOnceWith("exact");
  expect(onCreateTopic).not.toHaveBeenCalled();
});

test("retries the last option after failure and consumes repeated Enter during creation", async () => {
  render(Toaster);
  const pending = Promise.withResolvers<string>();
  const onCreateTopic = vi
    .fn()
    .mockRejectedValueOnce(new Error("Offline"))
    .mockReturnValue(pending.promise);
  const onSelectTopic = vi.fn();
  const onSubmit = vi.fn();
  render(MessageComposer, {
    value: "",
    topics: [{ id: "one", title: "Fix login bug", color: "blue" }],
    onCreateTopic,
    onSelectTopic,
    onSubmit,
  });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "#Fix login");
  await fireEvent.keyDown(editor, { key: "ArrowDown" });
  await fireEvent.keyDown(editor, { key: "Enter" });
  await screen.findByRole("alert");
  expect(editor.textContent).toBe("#Fix login");
  await fireEvent.keyDown(editor, { key: "Enter" });
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onCreateTopic.mock.calls).toEqual([["Fix login"], ["Fix login"]]);
  pending.resolve("new");
  await waitFor(() => expect(onSelectTopic).toHaveBeenCalledExactlyOnceWith("new"));
  expect(editor.textContent).toBe("");
  expect(onSubmit).not.toHaveBeenCalled();
});

test.each([
  { title: "Loading", loading: true, composing: false },
  { title: "x".repeat(61), loading: false, composing: false },
  { title: "Input", loading: false, composing: true },
])(
  "consumes no creation or message submission for $title during blocked Enter",
  async ({ title, loading, composing }) => {
    const onCreateTopic = vi.fn();
    const onSubmit = vi.fn();
    render(MessageComposer, {
      value: "",
      topics: [],
      topicsLoading: loading,
      onCreateTopic,
      onSubmit,
    });
    const editor = screen.getByRole("textbox");
    await userEvent.type(editor, "#" + title);
    await fireEvent.keyDown(editor, { key: "Enter", isComposing: composing });
    expect(onCreateTopic).not.toHaveBeenCalled();
    expect(onSubmit).not.toHaveBeenCalled();
  },
);

test("sends a hash title as a message when the send button is clicked", async () => {
  const onCreateTopic = vi.fn();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", topics: [], onCreateTopic, onSubmit });
  await userEvent.type(screen.getByRole("textbox"), "#New");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(onCreateTopic).not.toHaveBeenCalled();
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("#New", "immediate");
});

test("selects the exact topic when it arrives on a later page", async () => {
  const onSelectTopic = vi.fn();
  const partial = { id: "partial", title: "Design review", color: "blue" };
  const component = render(MessageComposer, {
    value: "",
    topics: [partial],
    topicsLoading: true,
    onCreateTopic: vi.fn(),
    onSelectTopic,
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "#Design");
  await fireEvent.keyDown(editor, { key: "ArrowDown" });
  await component.rerender({
    value: "#Design",
    topicsLoading: false,
    topics: [partial, { ...partial, id: "exact", title: "Design" }],
  });
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSelectTopic).toHaveBeenCalledExactlyOnceWith("exact");
});

const mentions = [
  {
    kind: "bot",
    name: "Reviewer",
    bot: { name: "Reviewer", avatar_shape: "ghost", avatar_color: "green" },
  },
  {
    kind: "topic",
    name: "Review notes",
    bot: { name: "Atlas", avatar_shape: "cloud", avatar_color: "purple" },
  },
  { kind: "topic", name: "发布" },
] as const;

test("filters mentions after whitespace and inserts a topic without sending", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", mentions: [...mentions], onSubmit });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "a@b ");
  expect(screen.queryByRole("listbox")).toBeNull();
  await userEvent.keyboard("@REV");
  const bot = await screen.findByRole("option", { name: "Reviewer" });
  expect(bot.querySelector("path")?.getAttribute("d")).toBe(avatarShapes.ghost);
  const topic = screen.getByRole("option", { name: "Atlas #Review notes" });
  expect(topic.querySelector("path")?.getAttribute("d")).toBe(avatarShapes.cloud);
  expect(topic.querySelector("path")?.getAttribute("fill")).toBe(avatarColors.purple);
  expect(screen.getAllByRole("option")).toHaveLength(2);
  await fireEvent.keyDown(editor, { key: "ArrowDown" });
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(editor.textContent).toBe("a@b Atlas #Review notes ");
  expect(editor.querySelector('[data-mention="topic"] path')?.getAttribute("d")).toBe(
    avatarShapes.cloud,
  );
  expect(onSubmit).not.toHaveBeenCalled();
});

test("keeps IME confirmation separate from Tab insertion and dismisses with Escape", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", mentions: [...mentions], onSubmit });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "@");
  await screen.findByRole("listbox");
  await fireEvent.compositionStart(editor);
  await fireEvent.keyDown(editor, { key: "Enter", isComposing: true, keyCode: 229 });
  await fireEvent.compositionEnd(editor);
  await userEvent.keyboard("Rev");
  await screen.findByRole("option", { name: "Reviewer" });
  expect(editor.textContent).toBe("@Rev");
  expect(onSubmit).not.toHaveBeenCalled();
  await fireEvent.keyDown(editor, { key: "Tab" });
  expect(editor.textContent).toBe("Reviewer ");
  await userEvent.keyboard("@");
  await screen.findByRole("listbox");
  await fireEvent.keyDown(editor, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
  expect(editor.textContent).toBe("Reviewer @");
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("[bot:Reviewer] @", "immediate");
});

test("inserts a mobile topic mention at the caret and keeps the following text", async () => {
  render(MobileMessageComposer, {
    value: "请 @发 进度",
    mentions: [...mentions],
    commands: [],
    busy: false,
    submitDisabled: false,
    onSubmit: vi.fn(),
  });
  const editor = screen.getByRole("textbox");
  editor.focus();
  const selection = window.getSelection()!;
  selection.collapse(editor.querySelector("p")!.firstChild, 4);
  await fireEvent(document, new Event("selectionchange"));
  await fireEvent.click(await screen.findByRole("option", { name: "#发布" }));
  expect(editor.textContent).toBe("请 #发布 进度");
});

test("wraps to the last mention with ArrowUp before inserting with Tab", async () => {
  render(MessageComposer, { value: "", mentions: [...mentions], onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "@");
  await screen.findByRole("option", { name: "#发布" });
  await fireEvent.keyDown(editor, { key: "ArrowUp" });
  await fireEvent.keyDown(editor, { key: "Tab" });
  expect(editor.textContent).toBe("#发布 ");
});

test("restores atomic bot and topic chips and submits their original tokens", async () => {
  const onSubmit = vi.fn();
  const value = "[bot:Reviewer] check\n[topic:Review notes] `[bot:example]`";
  render(MessageComposer, { value, mentions: [...mentions], onSubmit });
  const editor = screen.getByRole("textbox");
  expect(editor.querySelectorAll('[contenteditable="false"] [data-mention]')).toHaveLength(2);
  expect(editor.querySelector('[data-mention="bot"] path')?.getAttribute("d")).toBe(
    avatarShapes.ghost,
  );
  expect(editor.textContent).toContain("Atlas #Review notes `[bot:example]`");
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith(value, "immediate");
});
