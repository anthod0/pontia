import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import ThoughtSummary from "../../src/lib/components/session-chat/ThoughtSummary.svelte";
import type { SessionChatThoughtStep } from "../../src/lib/session-chat/sessionChat";

function step(overrides: Partial<SessionChatThoughtStep> = {}): SessionChatThoughtStep {
  return {
    id: "thought-1",
    kind: "thinking",
    title: "Thinking",
    status: null,
    content: "Inspecting the project.",
    occurredAt: "2026-06-11T00:00:00Z",
    ...overrides,
  };
}

test.each([
  {
    title: "Web search",
    managedToolUse: {
      tool_name: "WebSearch",
      input: { type: "web_search" as const, query: "cargo offline" },
    },
    disclosure: "Show cargo offline details",
  },
  { title: "custom", managedToolUse: undefined, disclosure: "Show custom parameters" },
  {
    title: "Run command",
    managedToolUse: { tool_name: "bash", input: { type: "bash" as const, command: "echo input" } },
    disclosure: "Show Run command details",
  },
])(
  "$title keeps live output inside its disclosure and updates without duplication",
  async ({ title, managedToolUse, disclosure }) => {
    const user = userEvent.setup();
    const live = step({
      id: "live-call",
      kind: "tool_call",
      title,
      managedToolUse,
      content: "input",
      executionStatus: "running",
      processOutput: { text: "first chunk", truncated: false },
    });
    const { rerender } = render(ThoughtSummary, { props: { steps: [live], active: true } });
    await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
    expect(screen.queryByText("first chunk")).not.toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: disclosure }));
    expect(screen.getByText("first chunk")).toBeVisible();
    expect(screen.getByRole("status")).toBeVisible();
    const updated = {
      ...live,
      processOutput: { text: "first chunk and second", truncated: false },
    };
    await rerender({ steps: [updated], active: true });
    expect(screen.queryByText("first chunk")).not.toBeInTheDocument();
    expect(screen.getByText("first chunk and second")).toBeVisible();
    await rerender({
      steps: [
        {
          ...updated,
          executionStatus: "succeeded",
          result: { content: "first chunk and second", status: null, occurredAt: null },
        },
      ],
      active: true,
    });
    expect(screen.getAllByText("first chunk and second")).toHaveLength(1);
    await rerender({
      steps: [
        {
          ...updated,
          executionStatus: "failed",
          result: { content: "native failure", status: "error", occurredAt: null },
        },
      ],
      active: true,
    });
    expect(screen.getByText("native failure")).toBeVisible();
    expect(screen.getByText("first chunk and second")).toBeVisible();
  },
);

test.each(["read", "write", "edit"] as const)(
  "live %s calls stay grouped and preserve disclosure state as calls and results arrive",
  async (operation) => {
    const user = userEvent.setup();
    const fileCall = (id: string): SessionChatThoughtStep =>
      step({
        id,
        kind: "tool_call",
        title: `${operation} file`,
        content: `${id}.ts`,
        managedToolUse: { tool_name: operation, input: { type: operation, path: `${id}.ts` } },
        executionStatus: "running",
      });
    const first = fileCall("a");
    const { rerender } = render(ThoughtSummary, { props: { steps: [first], active: true } });
    await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Show .*1 file details$/ }));
    expect(screen.getByRole("status")).toBeVisible();

    const completed: SessionChatThoughtStep = {
      ...first,
      executionStatus: "succeeded",
      result: { content: "first file result", status: null, occurredAt: null },
    };
    const second = fileCall("b");
    await rerender({ steps: [completed, second], active: true });
    expect(screen.getByRole("button", { name: /^Hide .*2 files details$/ })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    const firstResult = (_: string, element: Element | null) =>
      element?.textContent === "first file result" &&
      !Array.from(element.children).some((child) => child.textContent === "first file result");
    expect(screen.getAllByText(firstResult)).toHaveLength(1);
    expect(screen.getByText(firstResult)).toBeVisible();
    expect(screen.getAllByRole("status")).toHaveLength(2);

    await user.click(screen.getByRole("button", { name: /^Hide .*2 files details$/ }));
    await rerender({
      steps: [
        completed,
        {
          ...second,
          executionStatus: "failed",
          result: { content: "second file failed", status: "error", occurredAt: null },
        },
      ],
      active: false,
    });
    expect(screen.queryByText(firstResult)).not.toBeInTheDocument();
    expect(screen.queryByText("second file failed")).not.toBeInTheDocument();
    expect(screen.queryByRole("status", { name: "" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Show .*2 files details$/ }));
    expect(screen.getByText("second file failed")).toBeVisible();
  },
);

test.each([74, 150])("expanding %i steps mounts only the selected tool output", async (count) => {
  const user = userEvent.setup();
  const steps = Array.from({ length: count }, (_, index) =>
    step({
      id: String(index),
      kind: "tool_call",
      title: `Tool ${index}`,
      result: { status: null, occurredAt: null, content: `Output ${index}` },
    }),
  );
  const { container } = render(ThoughtSummary, { props: { steps } });
  expect(container.textContent).not.toContain("Output ");
  await user.click(screen.getByLabelText("Show agent work steps"));
  expect(container.textContent).not.toContain("Output ");
  const last = screen.getByLabelText(`Show Tool ${count - 1} parameters`);
  await user.click(last);
  expect(container.querySelectorAll("pre")).toHaveLength(1);
  expect(screen.getByText(`Output ${count - 1}`)).toBeVisible();
  await user.click(last);
  expect(container.textContent).not.toContain("Output ");
});

test("completed work expands inline from its summary heading", async () => {
  const user = userEvent.setup();
  render(ThoughtSummary, {
    props: {
      steps: [
        step({ id: "thought-1", content: "Inspecting the project." }),
        step({
          id: "thought-2",
          kind: "tool_call",
          title: "Read file",
          content: "AGENTS.md",
          managedToolUse: { tool_name: "read", input: { type: "read", path: "AGENTS.md" } },
        }),
        step({ id: "unknown-1", kind: "tool_call", title: "Custom tool", content: "secret input" }),
        step({ id: "result-1", kind: "tool_result", title: "Read file", content: "File contents" }),
      ],
    },
  });

  const trigger = screen.getByRole("button", { name: "Show agent work steps" });
  expect(trigger).toHaveTextContent("4 steps");
  expect(screen.getByText("Inspecting the project.")).not.toBeVisible();

  await user.click(trigger);

  expect(screen.getByRole("button", { name: "Hide agent work steps" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  expect(screen.getByLabelText("Thinking")).toBeInTheDocument();
  expect(screen.getByText("Inspecting the project.")).toBeInTheDocument();
  expect(screen.getByText("Read 1 file")).toBeInTheDocument();
  expect(screen.queryByText("AGENTS.md")).not.toBeInTheDocument();
  expect(screen.getByText("Custom tool")).toBeInTheDocument();
  expect(screen.queryByText("secret input")).not.toBeInTheDocument();
  expect(screen.queryByText("File contents")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Show Read file result" }));
  expect(screen.getByText("File contents")).toBeVisible();

  await user.click(screen.getByRole("button", { name: "Show Custom tool parameters" }));

  expect(screen.getByRole("button", { name: "Hide Custom tool parameters" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  expect(screen.getByText("secret input")).toBeInTheDocument();
});

test("groups adjacent file operations by type and reveals their file lists", async () => {
  const user = userEvent.setup();
  render(ThoughtSummary, {
    props: {
      active: true,
      steps: [
        step({
          id: "read-1",
          kind: "tool_call",
          title: "Read file",
          content: "a.ts",
          managedToolUse: { tool_name: "read", input: { type: "read", path: "a.ts" } },
        }),
        step({
          id: "read-2",
          kind: "tool_call",
          title: "Read file",
          content: "b.ts",
          managedToolUse: { tool_name: "read", input: { type: "read", path: "b.ts" } },
        }),
        step({
          id: "write-1",
          kind: "tool_call",
          title: "Write file",
          content: "c.ts",
          managedToolUse: { tool_name: "write", input: { type: "write", path: "c.ts" } },
        }),
        step({
          id: "write-2",
          kind: "tool_call",
          title: "Write file",
          content: "d.ts",
          managedToolUse: { tool_name: "write", input: { type: "write", path: "d.ts" } },
        }),
        step({
          id: "edit-1",
          kind: "tool_call",
          title: "Edit file",
          content: "e.ts",
          managedToolUse: {
            tool_name: "edit",
            input: { type: "edit", path: "e.ts", edits_count: 1 },
          },
        }),
        step({
          id: "edit-2",
          kind: "tool_call",
          title: "Edit file",
          content: "f.ts",
          managedToolUse: {
            tool_name: "edit",
            input: { type: "edit", path: "f.ts", edits_count: 1 },
          },
        }),
      ],
    },
  });

  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));

  expect(screen.getByText("Read 2 files")).toBeInTheDocument();
  expect(screen.getByText("Write 2 files")).toBeInTheDocument();
  expect(screen.getByText("Edit 2 files")).toBeInTheDocument();
  expect(screen.queryByText("a.ts")).not.toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Show Read 2 files details" }));

  expect(screen.getByRole("button", { name: "Hide Read 2 files details" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  expect(screen.getByText("a.ts")).toBeInTheDocument();
  expect(screen.getByText("b.ts")).toBeInTheDocument();
});

test("expanded commands show and copy the supplied command and output", async () => {
  const user = userEvent.setup();
  const command = "/usr/bin/bash -lc 'pnpm test'";
  const call = step({
    kind: "tool_call",
    content: command,
    managedToolUse: { tool_name: "bash", input: { type: "bash", command } },
    result: {
      status: "error",
      occurredAt: null,
      content: "\n    compiling\r\n\n  \nerror: failed\n",
    },
  });
  const { rerender } = render(ThoughtSummary, { props: { steps: [call] } });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  expect(screen.queryByTitle(command)).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Show Run command details" }));
  expect(screen.getByTitle(command)).toHaveTextContent(command);
  expect(screen.getByRole("status")).toHaveTextContent(/^Failed$/);
  expect(screen.getByText("error: failed").closest("pre")?.textContent).toBe(
    "    compiling\n\nerror: failed",
  );
  await user.click(screen.getByRole("button", { name: "Copy command" }));
  expect(await navigator.clipboard.readText()).toBe(command);
  await user.click(screen.getByRole("button", { name: "Copy output" }));
  expect(await navigator.clipboard.readText()).toBe("    compiling\n\nerror: failed");
  await rerender({ steps: [{ ...call, exitCode: 101 }] });
  expect(screen.getByRole("status")).toHaveTextContent("Exit code 101");
});

test("opening a long command log and receiving new output scroll to the end", async () => {
  const user = userEvent.setup();
  const call = step({
    kind: "tool_call",
    content: "run",
    managedToolUse: { tool_name: "bash", input: { type: "bash", command: "run" } },
    executionStatus: "running",
    processOutput: { text: "Starting", truncated: false },
  });
  const { rerender } = render(ThoughtSummary, { props: { steps: [call] } });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await fireEvent.click(screen.getByRole("button", { name: "Show Run command details" }));
  const viewport = screen.getByText("Starting").closest("pre")!.parentElement!;
  Object.defineProperty(viewport, "scrollHeight", { configurable: true, value: 800 });
  await waitFor(() => expect(viewport.scrollTop).toBe(800));
  Object.defineProperty(viewport, "scrollHeight", { value: 1000 });
  await rerender({
    steps: [{ ...call, processOutput: { text: "Starting\nFinished", truncated: false } }],
  });
  await waitFor(() => expect(viewport.scrollTop).toBe(1000));
});

test("streaming updates and activity changes preserve the user disclosure state", async () => {
  const user = userEvent.setup();
  const { rerender } = render(ThoughtSummary, {
    props: { steps: [step()], active: false },
  });

  await rerender({ active: true });
  expect(screen.getByRole("button", { name: "Show agent work steps" })).toHaveAttribute(
    "aria-expanded",
    "false",
  );

  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await rerender({ steps: [step({ content: "Updated thinking." })] });
  expect(screen.getByText("Updated thinking.")).toBeVisible();

  await rerender({ active: false });
  expect(screen.getByRole("button", { name: "Hide agent work steps" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );

  await rerender({ active: true });
  expect(screen.getByRole("button", { name: "Hide agent work steps" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );

  await user.click(screen.getByRole("button", { name: "Hide agent work steps" }));
  await rerender({ steps: [step({ content: "More thinking." })] });
  expect(screen.getByRole("button", { name: "Show agent work steps" })).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await waitFor(() => expect(screen.getByText("More thinking.")).not.toBeVisible());
});

test("native errors and question answers remain inspectable without assistant text", async () => {
  const user = userEvent.setup();
  render(ThoughtSummary, {
    props: {
      steps: [
        step({
          id: "error",
          kind: "tool_result",
          title: "Native error",
          status: "error",
          content: "workspace routing discovery failed",
        }),
        step({
          id: "answers",
          kind: "tool_result",
          title: "Questions and answers",
          content: "Questions: Color?\nAnswers: Green",
        }),
      ],
    },
  });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Show Native error result" }));
  expect(screen.getByText("workspace routing discovery failed")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Show Questions and answers result" }));
  expect(screen.getByText(/Questions: Color.*Answers: Green/s)).toBeVisible();
});

test.each(["exec finished successfully", '{"count":9007199254740993,"count":2}\n'])(
  "preserves the exact native tool result %j",
  async (content) => {
    const user = userEvent.setup();
    render(ThoughtSummary, {
      props: { steps: [step({ kind: "tool_result", title: "exec", content })] },
    });
    await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
    await user.click(screen.getByRole("button", { name: "Show exec result" }));
    const output = screen.getByText(content, { normalizer: (value) => value });
    expect(output).toBeVisible();
  },
);

test("multi-file calls reveal all changes and keep execution output through updates", async () => {
  const user = userEvent.setup();
  const call = step({
    id: "patch",
    kind: "tool_call",
    title: "Change files",
    content: "a.txt\nb.txt\nd.txt",
    managedToolUse: {
      tool_name: "fileChange",
      input: {
        type: "file_changes",
        changes: [
          { path: "a.txt", operation: "add", diff: "new content" },
          { path: "b.txt", operation: "update", move_path: "c.txt", diff: "-before\n+after" },
          { path: "d.txt", operation: "delete", diff: "removed content" },
        ],
      },
    },
    executionStatus: "running",
  });
  const { rerender } = render(ThoughtSummary, { props: { steps: [call], active: true } });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  expect(screen.queryByText("new content")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Show Change 3 files details" }));
  for (const content of ["new content", "before", "after", "removed content"]) {
    expect(screen.getByText(content)).toBeVisible();
  }
  expect(screen.getByRole("status")).toBeVisible();
  await rerender({
    steps: [
      {
        ...call,
        executionStatus: "failed",
        result: { content: "permission denied", status: "error", occurredAt: null },
      },
    ],
    active: false,
  });
  expect(screen.getByText("permission denied")).toBeVisible();
  expect(screen.getByText("after")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Hide Change 3 files details" }));
  expect(screen.queryByText("permission denied")).not.toBeInTheDocument();
});

test("active work names its latest step and completed work counts its steps", async () => {
  const steps = [
    step({ id: "thinking" }),
    step({
      id: "bash",
      kind: "tool_call",
      title: "Run command",
      content: "pnpm test",
      managedToolUse: { tool_name: "bash", input: { type: "bash", command: "pnpm test" } },
    }),
  ];
  const { rerender } = render(ThoughtSummary, { props: { steps, active: true } });
  const trigger = screen.getByRole("button", { name: "Show agent work steps" });
  expect(trigger).toHaveTextContent("Run command");
  await rerender({ steps, active: false });
  expect(trigger).toHaveTextContent("2 steps");
});

test("managed plans show every entry and its current state", async () => {
  const user = userEvent.setup();
  render(ThoughtSummary, {
    props: {
      steps: [
        step({
          id: "plan",
          kind: "tool_call",
          title: "Plan",
          content: "Inspect ACP handling\nAdd coverage\nRun checks",
          managedToolUse: {
            tool_name: "plan",
            input: {
              type: "plan",
              entries: [
                { content: "Inspect ACP handling", priority: "high", status: "completed" },
                { content: "Add coverage", priority: "medium", status: "in_progress" },
                { content: "Run checks", priority: "low", status: "pending" },
              ],
            },
          },
        }),
      ],
    },
  });

  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  for (const [entry, status] of [
    ["Inspect ACP handling", "completed"],
    ["Add coverage", "in_progress"],
    ["Run checks", "pending"],
  ]) {
    expect(screen.getByRole("listitem", { name: `${entry}: ${status}` })).toBeVisible();
  }
});

test("expands long fallback parameters and copies the original arguments and unwrapped output", async () => {
  const user = userEvent.setup();
  const note = "one\ntwo\nthree\nfour";
  const args = JSON.stringify({ note, labels: ["bug"] });
  render(ThoughtSummary, {
    props: {
      steps: [
        step({
          kind: "tool_call",
          title: "MCP",
          content: args,
          result: {
            status: null,
            occurredAt: null,
            content: JSON.stringify([{ type: "text", text: '{"issue":412}' }]),
          },
        }),
      ],
    },
  });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Show MCP parameters" }));
  await user.click(screen.getByRole("button", { name: /Show all/ }));
  expect(screen.getByText("one two three four")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Copy", exact: true }));
  expect(await navigator.clipboard.readText()).toBe(args);
  await user.click(screen.getByRole("button", { name: "Copy output" }));
  expect(await navigator.clipboard.readText()).toBe('{\n  "issue": 412\n}');
});

test("search results expose web destinations and retain unrecognized output", async () => {
  const user = userEvent.setup();
  const call = step({
    kind: "tool_call",
    managedToolUse: { tool_name: "WebSearch", input: { type: "web_search", query: "manual" } },
    result: {
      status: null,
      occurredAt: null,
      content: 'Links: [{"title":"Manual","url":"https://example.org/docs"}]\n\nSummary',
    },
  });
  const { rerender } = render(ThoughtSummary, { props: { steps: [call] } });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Show manual details" }));
  expect(screen.getByRole("link", { name: /Manual/ })).toHaveAttribute(
    "href",
    "https://example.org/docs",
  );
  const invalid = 'Links: [{"title":"Manual","url":"javascript:void(0)"}]';
  await rerender({ steps: [{ ...call, result: { ...call.result!, content: invalid } }] });
  expect(screen.queryByRole("link")).toBeNull();
  expect(screen.getByText(invalid)).toBeVisible();
});

test("a successful patch exposes workspace-relative names and the diff without its repeated summary", async () => {
  const user = userEvent.setup();
  const path = "/work/app/src/a.ts";
  const outside = "/work/app-copy/src/a.ts";
  render(ThoughtSummary, {
    props: {
      workspace: "/work/app/",
      steps: [
        step({
          kind: "tool_call",
          managedToolUse: {
            tool_name: "patch",
            input: {
              type: "file_changes",
              changes: [
                { operation: "update", path, move_path: outside, diff: "@@ -1 +1 @@\n-old\n+new" },
              ],
            },
          },
          result: {
            content: "Success. Updated the following files: a.ts",
            status: null,
            occurredAt: null,
          },
        }),
      ],
    },
  });
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Show Change 1 file details" }));
  expect(screen.getByTitle(path)).toHaveTextContent(/^src\/a\.ts$/);
  expect(screen.getByTitle(outside)).toHaveTextContent(outside);
  expect(screen.queryByText(/Success\. Updated/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Copy file path" }));
  expect(await navigator.clipboard.readText()).toBe(path);
});

test.each(["read", "custom"])(
  "bounds %s output DOM while preserving the full result for copying",
  async (tool) => {
    const user = userEvent.setup();
    const payload = (size: number) => JSON.stringify(Array(size).fill("value"));
    const call = (size: number) =>
      step({
        kind: "tool_call",
        title: "Custom",
        managedToolUse:
          tool === "read"
            ? { tool_name: "read_file", input: { type: "read", path: "snapshot.yml" } }
            : undefined,
        result: { status: null, occurredAt: null, content: payload(size) },
      });
    const { container, rerender } = render(ThoughtSummary, {
      props: { steps: [call(10)], active: true },
    });
    // A collapsed result must not allocate a DOM node for each token.
    const nodeCount = () => container.querySelectorAll("*").length;
    const collapsed = nodeCount();
    await rerender({ steps: [call(1000)] });
    expect(nodeCount()).toBe(collapsed);
    await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
    await user.click(
      screen.getByRole("button", {
        name: tool === "read" ? "Show Read 1 file details" : "Show Custom parameters",
      }),
    );
    // The custom tool's compact JSON crosses the highlighting limit only after formatting.
    await rerender({ steps: [call(tool === "read" ? 5000 : 4000)] });
    const expanded = nodeCount();
    await rerender({ steps: [call(8000)] });
    expect(nodeCount()).toBe(expanded);
    await user.click(screen.getByRole("button", { name: "Copy output" }));
    const copied = await navigator.clipboard.readText();
    expect(JSON.parse(copied)).toEqual(JSON.parse(payload(8000)));
  },
);
