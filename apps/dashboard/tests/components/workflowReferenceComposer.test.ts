import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import { workflowListItem } from "../workflowFixture";
import { createWorkflowReferenceDraft } from "../../src/features/workflows/referenceDraft.svelte";
import WorkflowComposerHarness from "./WorkflowComposerHarness.svelte";

beforeEach(() => {
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([
    workflowListItem,
    { ...workflowListItem, workflow_id: "wf_second", title: "Second workflow" },
  ]);
});

test("deduplicates workflow references by ID and removes them individually", async () => {
  const draftId = crypto.randomUUID();
  const draft = createWorkflowReferenceDraft(testDevice.id, draftId);
  render(WorkflowComposerHarness, { draftId, onSubmit: vi.fn() });

  draft.add({ workflow_id: "wf_mobile", title: "Old title" });
  draft.add({ workflow_id: "wf_mobile", title: "Mobile release" });

  expect(await screen.findAllByRole("group", { name: "Workflows: Mobile release" })).toHaveLength(
    1,
  );
  await fireEvent.click(
    screen.getByRole("button", { name: "Remove workflow reference: Mobile release" }),
  );

  expect(screen.queryByRole("group", { name: /Mobile release/ })).not.toBeInTheDocument();
  expect(screen.getByText("Quoted message")).toBeVisible();
});

test("Backspace at the start removes the last workflow before the message quote", async () => {
  const draftId = crypto.randomUUID();
  const draft = createWorkflowReferenceDraft(testDevice.id, draftId);
  draft.add({ workflow_id: "wf_mobile", title: "Mobile release" });
  draft.add({ workflow_id: "wf_second", title: "Second workflow" });
  render(WorkflowComposerHarness, { draftId, onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  await fireEvent.focus(editor);

  await fireEvent.keyDown(editor, { key: "Backspace" });
  expect(screen.queryByRole("group", { name: /Second workflow/ })).not.toBeInTheDocument();
  expect(screen.getByRole("group", { name: /Mobile release/ })).toBeVisible();
  expect(screen.getByText("Quoted message")).toBeVisible();

  await fireEvent.keyDown(editor, { key: "Backspace" });
  expect(screen.queryByRole("group", { name: /Mobile release/ })).not.toBeInTheDocument();
  expect(screen.getByText("Quoted message")).toBeVisible();

  await fireEvent.keyDown(editor, { key: "Backspace" });
  expect(screen.queryByText("Quoted message")).not.toBeInTheDocument();
});

test("serializes references before text, keeps them after failure, and clears them after success", async () => {
  const draftId = `bot:${crypto.randomUUID()}`;
  const draft = createWorkflowReferenceDraft(testDevice.id, draftId);
  draft.add({ workflow_id: "wf_mobile", title: "Saved release title" });
  draft.add({ workflow_id: "wf_second", title: "Second workflow" });
  const onSubmit = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(WorkflowComposerHarness, { draftId, value: "Please compare", onSubmit });
  expect(await screen.findByRole("group", { name: "Workflows: Mobile release" })).toBeVisible();
  const send = await screen.findByRole("button", { name: "Send" });

  await fireEvent.click(send);
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  expect(onSubmit).toHaveBeenLastCalledWith(
    '<workflow workflow_id="wf_mobile">Mobile release</workflow>\n<workflow workflow_id="wf_second">Second workflow</workflow>\nPlease compare',
    "immediate",
  );
  expect(screen.getByRole("group", { name: /Mobile release/ })).toBeVisible();
  expect(screen.getByRole("group", { name: /Second workflow/ })).toBeVisible();

  await waitFor(() => expect(send).toBeEnabled());
  await fireEvent.click(send);
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(2));
  await waitFor(() =>
    expect(screen.queryByRole("group", { name: /Mobile release/ })).not.toBeInTheDocument(),
  );
  expect(screen.queryByRole("group", { name: /Second workflow/ })).not.toBeInTheDocument();
});

test("disables workflow removal while a message is sending", async () => {
  const draftId = crypto.randomUUID();
  createWorkflowReferenceDraft(testDevice.id, draftId).add({
    workflow_id: "wf_mobile",
    title: "Mobile release",
  });
  let finish!: (sent: boolean) => void;
  const onSubmit = vi.fn(() => new Promise<boolean>((resolve) => (finish = resolve)));
  render(WorkflowComposerHarness, { draftId, value: "Review this", onSubmit });
  await fireEvent.click(await screen.findByRole("button", { name: "Send" }));

  expect(
    await screen.findByRole("button", { name: "Remove workflow reference: Mobile release" }),
  ).toBeDisabled();
  finish(false);
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: "Remove workflow reference: Mobile release" }),
    ).toBeEnabled(),
  );
});

test("allows a message containing only workflow references", async () => {
  const draftId = crypto.randomUUID();
  createWorkflowReferenceDraft(testDevice.id, draftId).add({
    workflow_id: "wf_mobile",
    title: "Mobile release",
  });
  const onSubmit = vi.fn().mockResolvedValue(true);
  render(WorkflowComposerHarness, { draftId, onSubmit });

  await fireEvent.click(await screen.findByRole("button", { name: "Send" }));

  await waitFor(() =>
    expect(onSubmit).toHaveBeenCalledWith(
      '<workflow workflow_id="wf_mobile">Mobile release</workflow>',
      "immediate",
    ),
  );
});
