import { afterEach, describe, expect, test, vi } from "vitest";

import { testDevice } from "./deviceFixture";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("workflow dashboard event invalidation", () => {
  test("refreshes workflow lists, the changed detail, and session relationships", async () => {
    const invalidate = vi
      .spyOn(testDevice.queryClient, "invalidateQueries")
      .mockResolvedValue(undefined);

    await testDevice.invalidation.invalidateQueriesForDashboardEvent({
      kind: "workflow_changed",
      workflow_id: "wf_release",
    });

    expect(invalidate).toHaveBeenCalledWith({ queryKey: [testDevice.id, "schedules"] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["workflows", testDevice.id] });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ["workflow", testDevice.id, "wf_release"],
    });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ["session-workflow", testDevice.id],
    });
  });

  test("refreshes every workflow detail after a resync event", async () => {
    const invalidate = vi
      .spyOn(testDevice.queryClient, "invalidateQueries")
      .mockResolvedValue(undefined);

    await testDevice.invalidation.invalidateQueriesForDashboardEvent({
      kind: "workflows_resync",
    });

    expect(invalidate).toHaveBeenCalledWith({ queryKey: [testDevice.id, "schedules"] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["workflows", testDevice.id] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["workflow", testDevice.id] });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ["session-workflow", testDevice.id],
    });
  });
});
