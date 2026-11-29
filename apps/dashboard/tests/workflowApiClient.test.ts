import { afterEach, describe, expect, test, vi } from "vitest";
import { testDevice } from "./deviceFixture";

function response(data: unknown): Response {
  return new Response(JSON.stringify({ data }), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("workflow API client", () => {
  test("uses the observable workflow endpoints and filters", async () => {
    const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
      if (url.endsWith("/sessions/session%201/workflow")) {
        return response({
          workflow: {
            has_related_workflows: true,
            agent_node: { workflow_id: "wf/1", node_id: "node/1" },
          },
        });
      }
      if (url.includes("/workflows?")) return response({ workflows: [] });
      if (url.endsWith("/context"))
        return response({ context: { workflow: { workflow_id: "wf/1" } } });
      if (url.endsWith("/pause"))
        return response({ workflow: { workflow_id: "wf/1", state: "paused" } });
      if (url.endsWith("/resume"))
        return response({ workflow: { workflow_id: "wf/1", state: "running" } });
      if (url.endsWith("/cancel")) {
        return response({
          workflow: { workflow_id: "wf/1", state: "cancelled" },
          control: { exit_requested_session_ids: [], exit_request_failed_session_ids: [] },
        });
      }
      throw new Error(`Unexpected request: ${url} ${init?.method}`);
    });
    vi.stubGlobal("fetch", fetchMock);

    await testDevice.api.listWorkflows({ botId: "bot/1", sessionId: "session 1" });
    await testDevice.api.getSessionWorkflow("session 1");
    await testDevice.api.getWorkflow("wf/1");
    await testDevice.api.controlWorkflow("wf/1", "pause");
    await testDevice.api.controlWorkflow("wf/1", "resume");
    await testDevice.api.cancelWorkflow("wf/1");

    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      "/api/v1/workflows?bot_id=bot%2F1&session_id=session+1",
      "/api/v1/sessions/session%201/workflow",
      "/api/v1/workflows/wf%2F1/context",
      "/api/v1/workflows/wf%2F1/pause",
      "/api/v1/workflows/wf%2F1/resume",
      "/api/v1/workflows/wf%2F1/cancel",
    ]);
    expect(fetchMock.mock.calls.slice(3).every(([, init]) => init?.method === "POST")).toBe(true);
  });
});
