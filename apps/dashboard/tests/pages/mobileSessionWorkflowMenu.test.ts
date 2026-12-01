import { mocks, session } from "./chat/fixtures";
import "../shallowRouting";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import MobileSessionChatHarness from "./MobileSessionChatHarness.svelte";
import { workflowDetail, workflowListItem } from "../workflowFixture";

test("opens the associated workflow detail from the mobile Session menu", async () => {
  const selected = session({ session_id: "session-node" });
  mocks.loadedSessions = [selected];
  mocks.sessions.set([selected]);
  mocks.sessionDetail.set({ session: selected, turns: [], queuedMessages: [], events: [] });
  vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
    has_related_workflows: true,
    agent_node: { workflow_id: "wf_mobile", node_id: "node-build" },
  });
  vi.spyOn(testDevice.api, "listWorkflows").mockImplementation(async (filters) =>
    filters.sessionId === selected.session_id ? [workflowListItem] : [],
  );
  vi.spyOn(testDevice.api, "getWorkflow").mockImplementation(async (id) => {
    if (id !== workflowDetail.workflow_id) throw new Error("Workflow not found");
    return workflowDetail;
  });

  render(MobileSessionChatHarness, { sessionId: selected.session_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
  const menu = within(await screen.findByRole("dialog"));
  await waitFor(() => expect(menu.getByRole("button", { name: "Workflows" })).toBeVisible());
  await fireEvent.click(menu.getByRole("button", { name: "Workflows" }));

  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
});

test("quotes a workflow into the mobile Session composer", async () => {
  const selected = session({ session_id: "session-node" });
  mocks.loadedSessions = [selected];
  mocks.sessions.set([selected]);
  mocks.sessionDetail.set({ session: selected, turns: [], queuedMessages: [], events: [] });
  vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
    has_related_workflows: true,
    agent_node: { workflow_id: "wf_mobile", node_id: "node-build" },
  });
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);

  render(MobileSessionChatHarness, { sessionId: selected.session_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
  const menu = within(await screen.findByRole("dialog"));
  await waitFor(() => expect(menu.getByRole("button", { name: "Workflows" })).toBeVisible());
  await fireEvent.click(menu.getByRole("button", { name: "Workflows" }));
  await screen.findByRole("heading", { name: "Mobile release" });

  await fireEvent.click(screen.getByRole("button", { name: "Quote" }));

  const editor = await screen.findByRole("textbox");
  expect(await screen.findByRole("group", { name: "Workflows: Mobile release" })).toBeVisible();
  expect(editor).toHaveTextContent("");
  expect(editor).toHaveFocus();
});

test("opens the related workflow list when an initiating Session has multiple workflows", async () => {
  const selected = session({ session_id: "session-origin" });
  mocks.loadedSessions = [selected];
  mocks.sessions.set([selected]);
  mocks.sessionDetail.set({ session: selected, turns: [], queuedMessages: [], events: [] });
  vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
    has_related_workflows: true,
    agent_node: null,
  });
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([
    workflowListItem,
    { ...workflowListItem, workflow_id: "wf_second", title: "Second workflow" },
  ]);

  render(MobileSessionChatHarness, { sessionId: selected.session_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
  const menu = within(await screen.findByRole("dialog"));
  await waitFor(() => expect(menu.getByRole("button", { name: "Workflows" })).toBeVisible());
  await fireEvent.click(menu.getByRole("button", { name: "Workflows" }));

  expect(await screen.findByRole("button", { name: /Mobile release/ })).toBeVisible();
  expect(screen.getByRole("button", { name: /Second workflow/ })).toBeVisible();
});

test("hides Workflows when the mobile Session has no related workflow", async () => {
  const selected = session({ session_id: "session-ordinary" });
  mocks.loadedSessions = [selected];
  mocks.sessions.set([selected]);
  mocks.sessionDetail.set({ session: selected, turns: [], queuedMessages: [], events: [] });
  vi.spyOn(testDevice.api, "getSessionWorkflow").mockResolvedValue({
    has_related_workflows: false,
    agent_node: null,
  });

  render(MobileSessionChatHarness, { sessionId: selected.session_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));

  await waitFor(() =>
    expect(
      within(screen.getByRole("dialog")).queryByRole("button", { name: "Workflows" }),
    ).toBeNull(),
  );
});
