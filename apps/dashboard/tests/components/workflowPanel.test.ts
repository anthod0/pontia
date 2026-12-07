import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import WorkflowPanel from "../../src/features/workflows/WorkflowPanel.svelte";
import type { WorkflowDetailView, WorkflowListItemView } from "../../src/api/types";
import { testDevice } from "../deviceFixture";

const listItem: WorkflowListItemView = {
  workflow_id: "wf_release",
  title: "Ship release",
  state: "running",
  origin: null,
  initiator_session_id: "origin",
  failure_message: null,
  agent_completed_count: 1,
  agent_active_count: 1,
  agent_total_count: 2,
  current_phase_name: "Build",
  node_statuses: [
    { id: "plan", node_id: "node_plan", status: "completed" },
    { id: "build", node_id: "node_build", status: "running" },
  ],
  started_at: "2026-11-30T01:00:00Z",
  completed_at: null,
  cancelled_at: null,
  definition_revision: 1,
  created_at: "2026-11-30T01:00:00Z",
  updated_at: "2026-11-30T01:05:00Z",
  elapsed_ms: 300_000,
  observation_error: null,
};

const detail: WorkflowDetailView = {
  ...listItem,
  cwd: "/work/pontia",
  blocked_reason: null,
  active_node_ids: ["node_build"],
  nodes: [
    {
      id: "plan",
      node_id: "node_plan",
      depends_on: [],
      phase: "Plan",
      title: "Plan release",
      instructions: "Plan the release.",
      execution_profile_id: "planner",
      execution_profile_name: "Release planner",
      client_type: "codex",
      client_key: "default",
      model: "gpt-5.4",
      status: "completed",
      session_id: "session_plan",
      session_state: "exited",
      completed_at: "2026-11-30T01:02:00Z",
      final_reply: "Release plan ready.",
      blocked_reason: null,
      failure_message: null,
    },
    {
      id: "build",
      node_id: "node_build",
      depends_on: ["plan"],
      phase: "Build",
      title: "Build release",
      instructions: "Build the release.",
      execution_profile_id: "builder",
      execution_profile_name: "",
      client_type: "acp",
      client_key: "grok",
      model: "grok-4.1",
      status: "running",
      session_id: "session_build",
      session_state: "busy",
      completed_at: null,
      final_reply: null,
      blocked_reason: null,
      failure_message: null,
    },
  ],
};

function renderPanel(overrides: Record<string, unknown> = {}) {
  return render(WorkflowPanel, {
    device: testDevice,
    items: [listItem],
    listLoading: false,
    listError: null,
    active: true,
    onretry: vi.fn(),
    onopensession: vi.fn(),
    onquote: vi.fn(),
    ...overrides,
  });
}

beforeEach(() => {
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(detail);
  vi.spyOn(testDevice.api, "controlWorkflow").mockResolvedValue({ ...detail, state: "paused" });
  vi.spyOn(testDevice.api, "cancelWorkflow").mockResolvedValue({
    workflow: { workflow_id: detail.workflow_id, state: "cancelled" },
    control: { exit_requested_session_ids: [], exit_request_failed_session_ids: [] },
  });
});

afterEach(() => {
  cleanup();
  testDevice.queryClient.clear();
  vi.restoreAllMocks();
});

describe("WorkflowPanel", () => {
  test("switches workflow status views and reveals finished workflows older than seven days", async () => {
    const recentFinished: WorkflowListItemView = {
      ...listItem,
      workflow_id: "wf_recent",
      title: "Recent finished workflow",
      state: "completed",
      completed_at: new Date().toISOString(),
      updated_at: new Date().toISOString(),
    };
    const oldFinished: WorkflowListItemView = {
      ...listItem,
      workflow_id: "wf_old",
      title: "Old finished workflow",
      state: "completed",
      completed_at: "2026-11-01T01:05:00Z",
      updated_at: "2026-11-01T01:05:00Z",
    };
    renderPanel({ items: [listItem, recentFinished, oldFinished] });

    expect(screen.getAllByRole("img", { name: /nodes done/ })).toHaveLength(1);
    expect(screen.getByRole("button", { name: /Ship release/ })).toBeVisible();
    expect(screen.queryByRole("button", { name: /Recent finished workflow/ })).toBeNull();
    await fireEvent.click(screen.getByRole("tab", { name: /Finished 2/ }));
    expect(screen.queryByRole("button", { name: /Ship release/ })).toBeNull();
    expect(screen.getByRole("button", { name: /Recent finished workflow/ })).toBeVisible();
    expect(screen.queryByRole("button", { name: /Old finished workflow/ })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Show older" }));
    expect(screen.getByRole("button", { name: /Old finished workflow/ })).toBeVisible();
  });

  test("summarizes active node progress from the workflow list", () => {
    renderPanel({
      items: [
        {
          ...listItem,
          agent_active_count: 1,
          node_statuses: [
            { id: "plan", node_id: "node_plan", status: "completed" },
            { id: "build", node_id: "node_build", status: "waiting_for_interaction" },
          ],
        },
      ],
    });

    expect(screen.getByRole("img", { name: "1 of 2 nodes done" }).children).toHaveLength(2);
    expect(screen.getByText("1 active")).toBeVisible();
  });

  test("shows node execution configuration without reply or instructions", async () => {
    renderPanel();
    await fireEvent.click(screen.getByRole("button", { name: /Ship release/ }));

    expect(await screen.findByRole("heading", { name: "Ship release" })).toBeVisible();
    await fireEvent.click(screen.getByRole("button", { name: /Plan release/ }));

    expect(screen.getByText("Codex")).toBeVisible();
    expect(screen.getByText("gpt-5.4")).toBeVisible();
    expect(screen.getByText("Release planner")).toBeVisible();
    expect(screen.queryByText("planner")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: /Build release/ }));
    expect(screen.getByText("builder")).toBeVisible();
    expect(screen.queryByText("Release plan ready.")).toBeNull();
    expect(screen.queryByText("Plan the release.")).toBeNull();
  });

  test("resumes a blocked workflow after its blockers are cleared", async () => {
    vi.mocked(testDevice.api.getWorkflow).mockResolvedValue({ ...detail, state: "blocked" });
    renderPanel({ selectedId: detail.workflow_id });
    await fireEvent.click(await screen.findByRole("button", { name: "Resume" }));
    expect(testDevice.api.controlWorkflow).toHaveBeenCalledWith(detail.workflow_id, "resume");
  });

  test("pauses a running workflow through the workflow control API", async () => {
    renderPanel({ selectedId: detail.workflow_id });
    await screen.findByRole("heading", { name: "Ship release" });

    await fireEvent.click(screen.getByRole("button", { name: "Pause" }));

    await waitFor(() => {
      expect(testDevice.api.controlWorkflow).toHaveBeenCalledWith("wf_release", "pause");
    });
  });

  test("quotes the open workflow into the current conversation", async () => {
    const onquote = vi.fn();
    renderPanel({ selectedId: detail.workflow_id, onquote });
    await screen.findByRole("heading", { name: "Ship release" });

    await fireEvent.click(screen.getByRole("button", { name: "Quote" }));

    expect(onquote).toHaveBeenCalledWith(detail);
  });

  test("quotes a workflow directly from the list without opening its detail", async () => {
    const onquote = vi.fn();
    const { container } = renderPanel({ onquote });

    await fireEvent.click(screen.getByRole("button", { name: "Quote" }));

    expect(onquote).toHaveBeenCalledWith(listItem);
    expect(testDevice.api.getWorkflow).not.toHaveBeenCalled();
    expect(container.querySelector("button button")).toBeNull();
  });

  test("requires confirmation before cancelling a workflow", async () => {
    renderPanel({ selectedId: detail.workflow_id });
    await screen.findByRole("heading", { name: "Ship release" });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    const dialog = await screen.findByRole("alertdialog");
    expect(testDevice.api.cancelWorkflow).not.toHaveBeenCalled();
    await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel workflow" }));

    await waitFor(() => {
      expect(testDevice.api.cancelWorkflow).toHaveBeenCalledWith("wf_release");
    });
  });

  test("opens an Agent Node Session while retaining the workflow context", async () => {
    const onopensession = vi.fn();
    renderPanel({ selectedId: detail.workflow_id, onopensession });
    await screen.findByRole("heading", { name: "Ship release" });
    await fireEvent.click(screen.getByRole("button", { name: /Build release/ }));
    const openAction = screen
      .getAllByRole("button", { name: "Open session" })
      .find((button) => button.textContent?.trim() === "Open session");
    expect(openAction).toBeDefined();
    await fireEvent.click(openAction!);

    expect(onopensession).toHaveBeenCalledWith("session_build", "wf_release");
  });

  test("shows dependency output when the current session node is expanded", async () => {
    renderPanel({ selectedId: detail.workflow_id, currentSessionId: "session_build" });
    await screen.findByRole("heading", { name: "Ship release" });
    await fireEvent.click(screen.getByRole("button", { name: /Build release/ }));
    await fireEvent.click(screen.getByText("Input from plan"));

    expect(screen.getByText("Release plan ready.")).toBeVisible();
  });

  test("marks an Agent Node from the session workflow relationship", async () => {
    renderPanel({
      selectedId: detail.workflow_id,
      currentSessionId: "another-session",
      currentSessionNodeId: "node_build",
    });
    await screen.findByRole("heading", { name: "Ship release" });

    expect(screen.getByText("This session")).toBeVisible();
    await fireEvent.click(screen.getByRole("button", { name: "All workflows" }));
    expect(screen.getByRole("button", { name: /Ship release/ })).toBeVisible();
  });

  test("auto-opens the related workflow again after switching sessions", async () => {
    const view = renderPanel({ currentSessionId: "session_build" });
    await screen.findByRole("heading", { name: "Ship release" });
    await fireEvent.click(screen.getByRole("button", { name: "All workflows" }));
    expect(screen.getByRole("button", { name: /Ship release/ })).toBeVisible();

    await view.rerender({ currentSessionId: "session_plan" });

    expect(await screen.findByRole("heading", { name: "Ship release" })).toBeVisible();
  });

  test("follows dependency chips", async () => {
    renderPanel({ selectedId: detail.workflow_id });
    await screen.findByRole("heading", { name: "Ship release" });
    await fireEvent.click(screen.getByRole("button", { name: /Plan release/ }));

    await fireEvent.click(screen.getByRole("button", { name: "build" }));
    expect(screen.getByRole("button", { name: /Build release/ })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
  });

  test("opens a session requiring input without expanding its node", async () => {
    const onopensession = vi.fn();
    vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue({
      ...detail,
      nodes: detail.nodes.map((node) =>
        node.id === "build"
          ? { ...node, status: "waiting_for_interaction", session_state: "waiting_for_interaction" }
          : node,
      ),
    });
    renderPanel({ selectedId: detail.workflow_id, onopensession });
    await screen.findByRole("heading", { name: "Ship release" });

    await fireEvent.click(screen.getByRole("button", { name: "Answer in session" }));

    expect(onopensession).toHaveBeenCalledWith("session_build", "wf_release");
    expect(screen.getByRole("button", { name: /Build release/ })).toHaveAttribute(
      "aria-expanded",
      "false",
    );
  });
});
