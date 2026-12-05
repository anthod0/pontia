import { render, screen } from "@testing-library/svelte";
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

test("opens the mobile command detail and copies the unwrapped command", async () => {
  const command = "/usr/bin/bash -lc 'git status'";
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
