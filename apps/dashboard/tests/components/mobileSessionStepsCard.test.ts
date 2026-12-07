import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { session } from "../pages/chat/fixtures";
import { testDevice } from "../deviceFixture";
import MobileSessionStepsCardHarness from "./MobileSessionStepsCardHarness.svelte";

vi.mock("$app/navigation", () => ({ pushState: vi.fn() }));

test("opens a read step in the mobile file preview", async () => {
  const onOpen = vi.fn();
  const selected = session({
    session_id: "session-1",
    workspace: "/workspace/pontia",
  });
  render(MobileSessionStepsCardHarness, {
    props: {
      session: selected,
      onOpen,
      steps: [
        {
          id: "step-1",
          kind: "tool_call",
          title: "read",
          status: "completed",
          content: "src/app.ts",
          occurredAt: null,
          managedToolUse: {
            toolName: "read",
            input: { type: "read", path: "src/app.ts" },
          },
        },
      ],
    },
  });
  const user = userEvent.setup();

  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Read 1 file" }));

  expect(onOpen).toHaveBeenCalledWith({
    device: testDevice,
    sessionId: "session-1",
    path: "/workspace/pontia/src/app.ts",
  });
});

test("opens the mobile command detail and copies the command", async () => {
  const command = "git status";
  render(MobileSessionStepsCardHarness, {
    props: {
      session: session({ session_id: "session-1" }),
      onOpen: vi.fn(),
      steps: [
        {
          id: "command",
          kind: "tool_call",
          title: "Run command",
          status: null,
          content: command,
          occurredAt: null,
          managedToolUse: { tool_name: "bash", input: { type: "bash", command } },
          processOutput: { text: "On branch main", truncated: false },
          executionStatus: "running",
        },
      ],
    },
  });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Run command" }));
  expect(screen.getByText("On branch main")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Copy command" }));
  expect(await navigator.clipboard.readText()).toBe("git status");
});

test("opens a mobile plan with the current status of each entry", async () => {
  render(MobileSessionStepsCardHarness, {
    props: {
      session: session({ session_id: "session-1" }),
      onOpen: vi.fn(),
      steps: [
        {
          id: "plan",
          kind: "tool_call",
          title: "Plan",
          status: null,
          content: "Inspect files\nAdd coverage\nRun checks",
          occurredAt: null,
          managedToolUse: {
            tool_name: "plan",
            input: {
              type: "plan",
              entries: [
                { content: "Inspect files", priority: "high", status: "completed" },
                { content: "Add coverage", priority: "medium", status: "in_progress" },
                { content: "Run checks", priority: "low", status: "pending" },
              ],
            },
          },
        },
      ],
    },
  });

  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "Plan" }));

  const sheet = within(screen.getByRole("dialog", { name: "Plan" }));
  expect(sheet.getByRole("listitem", { name: "Inspect files: completed" })).toBeVisible();
  expect(sheet.getByRole("listitem", { name: "Add coverage: in_progress" })).toBeVisible();
  expect(sheet.getByRole("listitem", { name: "Run checks: pending" })).toBeVisible();
});

test("opens search results from the query in the activity list", async () => {
  render(MobileSessionStepsCardHarness, {
    props: {
      session: session({ session_id: "session-1" }),
      onOpen: vi.fn(),
      steps: [
        {
          id: "search",
          kind: "tool_call",
          title: "webSearch",
          status: null,
          content: "",
          occurredAt: null,
          managedToolUse: {
            tool_name: "webSearch",
            input: { type: "web_search", query: "cargo offline" },
          },
          result: { content: "Cargo reference", status: null, occurredAt: null },
        },
      ],
    },
  });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Show agent work steps" }));
  await user.click(screen.getByRole("button", { name: "cargo offline" }));
  const sheet = within(screen.getByRole("dialog"));
  expect(sheet.getByText("cargo offline")).toBeVisible();
  expect(sheet.getByText("Cargo reference")).toBeVisible();
});
