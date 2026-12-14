import ShortcutManager from "../../../src/lib/components/shortcuts/ShortcutManager.svelte";
import { mocks, session, turn, workspace } from "./fixtures";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, onTestFinished, test, vi } from "vitest";
import { testDevice } from "../../deviceFixture";

const NewChatPage = (await import("../../../src/pages/NewChatPage.svelte")).default;

test.each(["desktop", "phone"])(
  "submits the selected configured agent's metadata on %s",
  async (viewport) => {
    const matchMedia = window.matchMedia;
    const media = vi.spyOn(window, "matchMedia").mockImplementation((query) => ({
      ...matchMedia(query),
      matches: viewport === "phone" && query.includes("max-width: 767px"),
    }));
    onTestFinished(() => media.mockRestore());
    const user = userEvent.setup();
    const metadata = { acp_agent_id: "kiro", custom: { preserved: true } };
    mocks.listSessionCreationOptions.mockResolvedValue([
      {
        id: "pi",
        name: "Pi",
        client_type: "pi",
        client_key: "default",
        supports_yolo: true,
        version: null,
        metadata: {},
      },
      {
        id: "opaque-choice",
        name: "Kiro",
        client_type: "acp",
        client_key: "kiro",
        supports_yolo: true,
        version: null,
        metadata,
      },
    ]);
    mocks.createSession.mockResolvedValue({ session: session(), initial_turn: turn() });
    render(NewChatPage);
    await user.click(await screen.findByLabelText("Agent client"));
    await user.click(await screen.findByText("Kiro"));
    document.body.style.pointerEvents = "";
    await user.type(screen.getByRole("textbox"), "Review the changes");
    await user.click(screen.getByRole("button", { name: "Start session" }));
    await waitFor(() =>
      expect(mocks.createSession).toHaveBeenCalledWith(
        expect.objectContaining({
          client_type: "acp",
          metadata: { ...metadata, source: "dashboard_chat", title_source: "input" },
          initial_task: { input: "Review the changes", metadata: { source: "dashboard_chat" } },
        }),
      ),
    );
  },
);

test("prevents creation while discovery is unavailable and recovers after an explicit retry", async () => {
  const user = userEvent.setup();
  mocks.listSessionCreationOptions.mockRejectedValueOnce(new Error("Discovery unavailable"));
  mocks.createSession.mockResolvedValue({ session: session(), initial_turn: turn() });
  render(NewChatPage);
  await waitFor(() => expect(mocks.toastError).toHaveBeenCalled());
  await user.type(screen.getByRole("textbox"), "Review the changes");
  expect(screen.getByRole("button", { name: "Start session" })).toBeDisabled();
  expect(mocks.createSession).not.toHaveBeenCalled();
  const notification = mocks.toastError.mock.lastCall?.[1];
  notification.action.onClick();
  await waitFor(() => expect(screen.getByRole("button", { name: "Start session" })).toBeEnabled());
  await user.click(screen.getByRole("button", { name: "Start session" }));
  await waitFor(() =>
    expect(mocks.createSession).toHaveBeenCalledWith(
      expect.objectContaining({ client_type: "pi" }),
    ),
  );
});

test("Alt+C and Alt+W switch the agent client and workspace, with Shift going back", async () => {
  mocks.listSessionCreationOptions.mockResolvedValue([
    {
      id: "pi",
      name: "Pi",
      client_type: "pi",
      client_key: "default",
      supports_yolo: true,
      metadata: {},
      version: "0.70.2",
    },
    {
      id: "kiro",
      name: "Kiro",
      client_type: "acp",
      client_key: "kiro",
      supports_yolo: true,
      metadata: {},
      version: "1.2.3",
    },
  ]);
  mocks.workspaces.set([
    workspace({ workspace_id: "ws-1", name: "first" }),
    workspace({ workspace_id: "ws-2", name: "second" }),
  ]);
  render(ShortcutManager);
  render(NewChatPage);
  const clientSelect = await screen.findByLabelText("Agent client");
  await waitFor(() => expect(clientSelect).toHaveTextContent("Pi"));
  expect(clientSelect).not.toHaveTextContent("0.70.2");

  await fireEvent.keyDown(window, { key: "a", code: "KeyA", altKey: true });
  expect(clientSelect).toHaveTextContent("Pi");
  await fireEvent.keyDown(window, { key: "c", code: "KeyC", altKey: true });
  expect(clientSelect).toHaveTextContent("Kiro");
  expect(clientSelect).not.toHaveTextContent("1.2.3");
  await fireEvent.keyDown(window, { key: "C", code: "KeyC", altKey: true, shiftKey: true });
  expect(clientSelect).toHaveTextContent("Pi");

  const workspaceSelect = screen.getByLabelText("Workspace", { exact: true });
  await waitFor(() => expect(workspaceSelect).toHaveTextContent("first"));
  await fireEvent.keyDown(window, { key: "w", code: "KeyW", altKey: true });
  expect(workspaceSelect).toHaveTextContent("second");
  await fireEvent.keyDown(window, { key: "w", code: "KeyW", altKey: true });
  expect(workspaceSelect).toHaveTextContent("first");
});

test.each([false, true])(
  "selects a workspace model and resets it when the workspace changes: %s",
  async (switchWorkspace) => {
    const models = vi.spyOn(testDevice.api, "listAgentClientModels").mockResolvedValue({
      version: null,
      fetched_at: Date.now(),
      default_model: "fast",
      models: [
        { id: "fast", name: "Fast", description: "" },
        { id: "deep", name: "Deep", description: "" },
      ],
    });
    mocks.listSessionCreationOptions.mockResolvedValue([
      {
        id: "kiro",
        name: "Kiro",
        client_type: "acp",
        client_key: "kiro",
        supports_yolo: true,
        model_catalog_key: "kiro",
        version: null,
        metadata: { acp_agent_id: "kiro" },
      },
    ]);
    mocks.workspaces.set([
      workspace({ workspace_id: "ws-1", name: "first" }),
      workspace({ workspace_id: "ws-2", name: "second" }),
    ]);
    mocks.createSession.mockResolvedValue({ session: session(), initial_turn: turn() });
    const user = userEvent.setup();
    render(ShortcutManager);
    render(NewChatPage);
    await user.click(await screen.findByRole("button", { name: "Fast" }));
    await user.click(await screen.findByLabelText("Deep"));
    document.body.style.pointerEvents = "";
    await waitFor(() =>
      expect(models).toHaveBeenCalledWith("acp", "kiro", expect.any(AbortSignal), "ws-1", true),
    );
    if (switchWorkspace) {
      await fireEvent.keyDown(window, { key: "w", code: "KeyW", altKey: true });
    }
    await user.type(screen.getByPlaceholderText("Describe a task…"), "Review the changes");
    await user.click(screen.getByRole("button", { name: "Start session" }));
    await waitFor(() => expect(mocks.createSession).toHaveBeenCalled());
    const request = mocks.createSession.mock.lastCall?.[0];
    expect(request.workspace_id).toBe(switchWorkspace ? "ws-2" : "ws-1");
    expect(request.model).toBe(switchWorkspace ? undefined : "deep");
    models.mockRestore();
  },
);

test("remembers YOLO by device and workspace and restores it only for supported clients", async () => {
  const user = userEvent.setup();
  const [pi, codex] = await mocks.listSessionCreationOptions();
  mocks.listSessionCreationOptions.mockResolvedValue([
    pi,
    codex,
    {
      ...codex,
      id: "custom",
      name: "Custom",
      client_type: "acp",
      client_key: "custom",
      supports_yolo: false,
    },
  ]);
  mocks.workspaces.set([workspace({ workspace_id: "one" }), workspace({ workspace_id: "two" })]);
  render(ShortcutManager);
  render(NewChatPage);
  const cycle = (key: string) =>
    fireEvent.keyDown(window, { key, code: "Key" + key.toUpperCase(), altKey: true });
  await waitFor(() => expect(screen.getByLabelText("Agent client")).toHaveTextContent("Pi"));
  expect(screen.queryByLabelText("Permission mode")).toBeNull();
  await cycle("c");
  const mode = await screen.findByLabelText("Permission mode");
  expect(mode).toHaveTextContent("Default permissions");
  await user.click(mode);
  await user.click(await screen.findByText("YOLO"));
  document.body.style.pointerEvents = "";
  expect(mode).toHaveTextContent("YOLO");
  expect(localStorage.getItem('pontia.chatYolo:["local","one"]')).toBe("true");
  await cycle("w");
  expect(mode).toHaveTextContent("Default permissions");
  await cycle("w");
  expect(mode).toHaveTextContent("YOLO");
  await cycle("c");
  expect(mode).toHaveTextContent("Default permissions");
  await user.click(mode);
  const unavailable = (await screen.findByText(/Custom doesn’t support YOLO/)).closest(
    '[role="option"]',
  );
  expect(unavailable).toHaveAttribute("data-disabled");
  await user.keyboard("{Escape}");
  document.body.style.pointerEvents = "";
  await cycle("c");
  expect(screen.queryByLabelText("Permission mode")).toBeNull();
  await cycle("c");
  expect(await screen.findByLabelText("Permission mode")).toHaveTextContent("YOLO");
  await user.type(screen.getByRole("textbox"), "Review");
  await user.click(screen.getByRole("button", { name: "Start session" }));
  await waitFor(() =>
    expect(mocks.createSession).toHaveBeenCalledWith(
      expect.objectContaining({ mode: "yolo", client_type: "codex", workspace_id: "one" }),
    ),
  );
});

test.each(["pi", "custom"])("omits remembered YOLO when starting %s", async (client) => {
  const user = userEvent.setup();
  localStorage.setItem('pontia.chatYolo:["local","workspace-1"]', "true");
  mocks.listSessionCreationOptions.mockResolvedValue([
    {
      id: client,
      name: client,
      client_type: client,
      client_key: "default",
      supports_yolo: client === "pi",
      version: null,
      metadata: {},
    },
  ]);
  render(NewChatPage);
  await user.type(await screen.findByRole("textbox"), "Review");
  await user.click(screen.getByRole("button", { name: "Start session" }));
  await waitFor(() => expect(mocks.createSession).toHaveBeenCalled());
  expect(mocks.createSession.mock.lastCall?.[0]).not.toHaveProperty("mode");
  expect(localStorage.getItem('pontia.chatYolo:["local","workspace-1"]')).toBe("true");
});
