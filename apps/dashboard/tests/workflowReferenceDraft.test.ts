import { expect, test, vi } from "vitest";

test("restores workflow references from the persisted draft ID and clears them after send", async () => {
  const draftId = crypto.randomUUID();
  const firstModule = await import("../src/features/workflows/referenceDraft.svelte");
  const first = firstModule.createWorkflowReferenceDraft("local", draftId);
  const release = { workflow_id: "wf_release", title: "Release readiness" };
  const billing = { workflow_id: "wf_billing", title: "Billing migration" };
  first.add(release);
  first.add(billing);

  vi.resetModules();
  const restored = (
    await import("../src/features/workflows/referenceDraft.svelte")
  ).createWorkflowReferenceDraft("local", draftId);
  expect(restored.references).toEqual([release, billing]);

  restored.clearSent([release, billing]);
  expect(restored.references).toEqual([]);
  expect(localStorage.getItem(`pontia.workflowReferenceDraft:["local","${draftId}"]`)).toBeNull();
});
