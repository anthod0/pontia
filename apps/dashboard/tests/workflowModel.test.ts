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
  execution_profile_name: null,
  client_type: null,
  client_key: null,
  model: null,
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

test("counts unread workflows with waiting, blocked, or failed node attention", () => {
  const blocked = {
    workflow_id: "wf_blocked",
    updated_at: "2026-11-30T01:00:00Z",
    attention: {
      id: "blocked",
      node_id: "node_blocked",
      status: "blocked" as const,
      reason_summary: "Needs a decision",
    },
  };
  const waiting = {
    ...blocked,
    workflow_id: "wf_running",
    attention: { ...blocked.attention, status: "waiting_for_interaction" as const },
  };
  const normal = { ...blocked, workflow_id: "wf_normal", attention: null };
  const readKeys = new Set([workflowAttentionKey(blocked)]);

  expect(unreadWorkflowAttentionCount([blocked, waiting, normal], readKeys)).toBe(1);
  expect(
    unreadWorkflowAttentionCount([{ ...blocked, updated_at: "2026-11-30T02:00:00Z" }], readKeys),
  ).toBe(1);
});
