import { describe, expect, test } from "vitest";
import type { WorkflowNodeView } from "../src/api/types";
import {
  unreadWorkflowAttentionCount,
  workflowAttentionKey,
  workflowStages,
} from "../src/features/workflows/model";

const node = (id: string, depends_on: string[] = []): WorkflowNodeView => ({
  id,
  node_id: `node_${id}`,
  depends_on,
  phase: "Build",
  title: id,
  instructions: id,
  execution_profile_id: null,
  status: "pending",
  session_id: null,
  session_state: null,
  completed_at: null,
  final_reply: null,
  blocked_reason: null,
  failure_message: null,
});

describe("workflowStages", () => {
  test("groups parallel nodes by their deepest dependency", () => {
    const stages = workflowStages([
      node("research_api"),
      node("research_ui"),
      node("implement_api", ["research_api"]),
      node("implement_ui", ["research_ui"]),
      node("integrate", ["implement_api", "implement_ui"]),
    ]);

    expect(stages.map((stage) => stage.nodes.map((item) => item.id))).toEqual([
      ["research_api", "research_ui"],
      ["implement_api", "implement_ui"],
      ["integrate"],
    ]);
  });

  test("rejects a workflow with a missing dependency", () => {
    expect(() => workflowStages([node("build", ["plan"])])).toThrow(
      "Workflow dependency not found: plan",
    );
  });
});

test("counts only unread blocked and failed workflow states", () => {
  const blocked = {
    workflow_id: "wf_blocked",
    state: "blocked" as const,
    updated_at: "2026-11-30T01:00:00Z",
  };
  const running = { ...blocked, workflow_id: "wf_running", state: "running" as const };
  const readKeys = new Set([workflowAttentionKey(blocked)]);

  expect(unreadWorkflowAttentionCount([blocked, running], readKeys)).toBe(0);
  expect(
    unreadWorkflowAttentionCount([{ ...blocked, updated_at: "2026-11-30T02:00:00Z" }], readKeys),
  ).toBe(1);
});
