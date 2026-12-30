import "../shallowRouting";
import { chatSwipe } from "../../src/lib/mobile/gestures";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { DeviceOfflineError } from "../../src/modes/public/apiAccess";
import { toast } from "svelte-sonner";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import type { AgentClientModels, BotMessagePage } from "../../src/api/types";
import { createSampleData } from "../../mock/data";
import { languagePreference, translate } from "../../src/lib/i18n";
import { testDevice } from "../deviceFixture";
import MobileBotChatHarness from "./MobileBotChatHarness.svelte";
import { workflowDetail, workflowListItem } from "../workflowFixture";

beforeEach(() => {
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 640 : 56;
  });
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
});

afterEach(() => vi.restoreAllMocks());

const id = "bmsg_01234567-89ab-7abc-8def-000000000001";
const message = {
  id,
  kind: "bot_reply",
  status: "normal",
  created_at: "2026-10-01T01:00:00Z",
  content: "Review this",
  todo: { state: "open", by: "bot", at: "2026-11-21T08:00:00Z" },
} as const;
const data: BotMessagePage = {
  bot: {
    bot_id: "review",
    name: "Reviewer",
    description: null,
    avatar_shape: "classic",
    avatar_color: "blue",
    client_type: "pi",
    client_key: "default",
    model: "test",
    reasoning_effort: null,
  },
  entries: [message],
  open_todo_count: 1,
  main_open_todo_count: 1,
  file_link_session: null,
  notice_session_id: null,
  generation_notice: null,
  next_before: null,
  status: { kind: "idle" },
};

function openChat(botId = "review", page = data) {
  testDevice.connection.sseStatus.set("open");
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(page);
  vi.spyOn(testDevice.access, "uploadStorageScope").mockResolvedValue("mobile-draft");
  return render(MobileBotChatHarness, { botId });
}

test("swiping a message left quotes it and focuses the composer", async () => {
  const { container } = openChat();
  onTestFinished(chatSwipe(container, vi.fn()));
  const text = await screen.findByText(message.content);
  const row = text.closest<HTMLElement>("[data-swipe-reply]")!;
  const point = (clientX: number) => ({ clientX, clientY: 100 });
  await fireEvent.touchStart(text, { touches: [point(200)] });
  await fireEvent.touchMove(text, { touches: [point(158)] });
  expect(row.style.translate).toBe("-42px 0");
  await fireEvent.touchMove(text, { touches: [point(108)] });
  expect(row.style.translate).toBe("-52px 0");
  await fireEvent.touchMove(text, { touches: [point(50)] });
  expect(row.style.translate).toBe("-56px 0");
  await fireEvent.touchEnd(text, { changedTouches: [point(50)] });
  expect(row.style.translate).toBe("");
  expect(await screen.findByRole("button", { name: /^Remove quote/ })).toBeVisible();
  await waitFor(() => expect(screen.getByRole("textbox")).toHaveFocus());
});

test("offers a refresh retry only while the mobile chat has no conversation to show", async () => {
  const notify = vi.spyOn(toast, "error").mockReturnValue("refresh");
  const read = vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockRejectedValueOnce(new Error("Server error"))
    .mockResolvedValueOnce(data)
    .mockRejectedValueOnce(new DeviceOfflineError());
  render(MobileBotChatHarness, { botId: crypto.randomUUID() });

  await userEvent.click(await screen.findByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("textbox")).toBeVisible();
  testDevice.connection.openEpoch.update((epoch) => (epoch ?? 0) + 1);
  await waitFor(() => expect(read).toHaveBeenCalledTimes(3));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(notify).toHaveBeenCalledOnce();
});

test("selecting /reload from the mobile command menu reloads the Bot and clears the draft", async () => {
  const anchor = new DOMRect(56, 760, 278, 44);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(anchor);
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([
    anchor,
  ] as unknown as DOMRectList);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(390);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(844);
  const reload = vi.spyOn(testDevice.api, "reloadBot").mockResolvedValue();
  const success = vi.spyOn(toast, "success").mockReturnValue("reload");
  openChat();
  const input = await screen.findByRole("textbox");
  await userEvent.type(input, "/");
  await userEvent.click(await screen.findByRole("option", { name: /\/reload/ }));
  await waitFor(() => expect(reload).toHaveBeenCalledExactlyOnceWith("review"));
  await waitFor(() => expect(input.textContent).toBe(""));
  expect(success).not.toHaveBeenCalled();
});

test("completes and reopens a todo from the mobile message menu", async () => {
  const change = vi
    .spyOn(testDevice.api, "setBotTodo")
    .mockImplementation(async (_bot, _id, open) => ({
      ...message,
      todo: { ...message.todo, state: open ? "open" : "done" },
    }));
  openChat();
  const actions = await screen.findByRole("button", { name: "Message actions" });
  await userEvent.click(actions);
  await userEvent.click(await screen.findByRole("menuitem", { name: "Mark done" }));
  expect(change).toHaveBeenCalledWith("review", id, false);
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  await userEvent.click(actions);
  await userEvent.click(await screen.findByRole("menuitem", { name: "Mark as todo" }));
  expect(change).toHaveBeenCalledWith("review", id, true);
});

test("opens a standalone message in the mobile context sheet by message ID", async () => {
  const context = vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [message],
    truncated: false,
  });
  openChat();
  await userEvent.click(await screen.findByRole("button", { name: "Message actions" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "View context" }));
  const sheet = within(await screen.findByRole("dialog", { name: "Context" }));
  await sheet.findByText("This message");
  expect(sheet.getByText("No other messages in this thread.")).toBeInTheDocument();
  expect(sheet.getByText(message.content)).toBeInTheDocument();
  expect(context).toHaveBeenCalledWith("review", id, expect.any(AbortSignal));
});

test("wraps the message preview when creating a topic from a long URL", async () => {
  const title = "ReleaseCandidateCompatibilityVerificationForMobileDashboard";
  const content = `${title}\nhttps://example.com/${"artifact".repeat(24)}`;
  vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [message],
    truncated: false,
  });
  openChat("review", { ...data, entries: [{ ...message, content }] });
  await userEvent.click(await screen.findByRole("button", { name: "Message actions" }));
  await userEvent.click(
    await screen.findByRole("menuitem", { name: "Create topic from this message" }),
  );
  const preview = await screen.findByText(content.replace("\n", " "), {
    selector: "[data-slot=dialog-description] span",
  });
  expect(preview).toHaveClass("wrap-anywhere", "line-clamp-3");
  expect(screen.getByRole("textbox", { name: "Topic title" })).toHaveValue(title);
});

test("clears the inline todo reply without a success toast after sending", async () => {
  const success = vi.spyOn(toast, "success").mockReturnValue("sent");
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [message],
    recently_resolved: [],
  });
  const send = vi
    .spyOn(testDevice.api, "sendBotMessage")
    .mockResolvedValue({ ...message, id: "new", kind: "user_input" });
  openChat();
  await fireEvent.click(await screen.findByRole("button", { name: "Todo · 1" }));
  const sheet = within(await screen.findByRole("dialog"));
  await fireEvent.click(await sheet.findByText("Review this"));
  const input = sheet.getByRole("textbox", { name: "Reply" });
  await fireEvent.input(input, { target: { value: "Thanks" } });
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(send).not.toHaveBeenCalled();
  await fireEvent.click(sheet.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(input).toHaveValue(""));
  expect(send).toHaveBeenCalledOnce();
  expect(success).not.toHaveBeenCalled();
});

test("quoting a todo returns to the current Bot draft and sends both together", async () => {
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [message],
    recently_resolved: [],
  });
  const send = vi
    .spyOn(testDevice.api, "sendBotMessage")
    .mockResolvedValue({ ...message, id: "new", kind: "user_input" });
  openChat();
  const input = await screen.findByRole("textbox");
  await userEvent.type(input, "Looks good");
  await fireEvent.click(screen.getByRole("button", { name: "Todo · 1" }));
  const sheet = within(await screen.findByRole("dialog"));
  await fireEvent.click(await sheet.findByText("Review this"));
  sheet.getByRole("button", { name: "More actions" }).focus();
  await userEvent.keyboard("{ArrowDown}");
  const menu = within(await screen.findByRole("menu", { hidden: true }));
  await fireEvent.click(menu.getByText("Quote"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.getByRole("button", { name: /^Remove quote/ })).toBeVisible();
  expect(input).toHaveTextContent("Looks good");
  await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      "review",
      `<user_quote message_id="${id}" speaker="Bot">Review this</user_quote>\nLooks good`,
    ),
  );
});

test("the mobile chat menu opens Bot settings for configuration", async () => {
  openChat();
  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
  const menu = within(await screen.findByRole("dialog"));
  expect(menu.queryByRole("button", { name: "Edit Bot" })).toBeNull();
  await fireEvent.click(menu.getByRole("button", { name: "Bot settings" }));
  await waitFor(() => expect(location.pathname).toBe("/dashboard/bots/review/manage"));
});

test("opens a workflow from the mobile Bot menu", async () => {
  vi.spyOn(testDevice.api, "listWorkflows").mockImplementation(async (filters) =>
    filters.botId === "review" ? [workflowListItem] : [],
  );
  vi.spyOn(testDevice.api, "getWorkflow").mockImplementation(async (id) => {
    if (id !== workflowDetail.workflow_id) throw new Error("Workflow not found");
    return workflowDetail;
  });
  openChat();

  await fireEvent.click(await screen.findByRole("button", { name: "Chat actions" }));
  await fireEvent.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: /Automation/ }),
  );
  await fireEvent.click(await screen.findByRole("tab", { name: "Workflows" }));
  await fireEvent.click(await screen.findByRole("button", { name: /Mobile release/ }));

  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
});

test("renders workflow references in a user message and opens the selected workflow", async () => {
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  openChat("review", {
    ...data,
    entries: [
      {
        id: "bmsg_01234567-89ab-7abc-8def-000000000002",
        kind: "user_input",
        status: "normal",
        created_at: "2026-10-01T01:01:00Z",
        content:
          'Before\n<workflow workflow_id="wf_mobile">Mobile release</workflow>\nBetween\n<workflow workflow_id="wf_second">Second release</workflow>\nAfter',
        todo: null,
      },
    ],
  });

  expect(await screen.findByText("Before")).toBeVisible();
  expect(screen.getByText("Between")).toBeVisible();
  expect(screen.getByText("After")).toBeVisible();
  expect(document.querySelectorAll("[data-workflow-reference]")).toHaveLength(2);

  await fireEvent.click(screen.getByRole("button", { name: "Open workflow Mobile release" }));
  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
});

test("opens an inline workflow entry on mobile", async () => {
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  openChat("review", {
    ...data,
    entries: [
      {
        id: "wf_mobile",
        kind: "workflow",
        workflow_id: "wf_mobile",
        title: "Creation snapshot",
        created_at: "2026-10-01T01:01:00Z",
      },
    ],
  });

  await fireEvent.click(
    await screen.findByRole("button", { name: "Open workflow Mobile release" }),
  );

  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
});

function emptyProfiles() {
  vi.spyOn(testDevice.api, "listAgentProfiles").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listAgentClients").mockResolvedValue(createSampleData().agentClients);
}

const hint = () => screen.findByRole("region", { name: "Make Reviewer work your way" });

test("closing the profile hint hides it only for the current Bot", async () => {
  emptyProfiles();
  const first = openChat();
  await fireEvent.click(
    within(await hint()).getByRole("button", { name: "Hide in Reviewer only" }),
  );
  first.unmount();
  const reopened = openChat();
  await screen.findByRole("textbox");
  expect(screen.queryByRole("region", { name: "Make Reviewer work your way" })).toBeNull();
  reopened.unmount();
  openChat("other");
  await screen.findByRole("textbox");
  expect(screen.queryByRole("region", { name: "Make Reviewer work your way" })).toBeVisible();
});

test.each(["zh-CN", "en", "ja"] as const)(
  "asking in %s retries the setup request and keeps the existing draft",
  async (locale) => {
    onTestFinished(() => languagePreference.set("system"));
    languagePreference.set(locale);
    emptyProfiles();
    const send = vi
      .spyOn(testDevice.api, "sendBotMessage")
      .mockRejectedValueOnce(new Error("Offline"))
      .mockResolvedValue({ ...message, id: "sent", kind: "user_input" });
    openChat();
    const input = await screen.findByRole("textbox");
    await userEvent.type(input, "My unfinished message");
    const ask = await screen.findByRole("button", {
      name: translate("bots.profileHint.askBot", { name: "Reviewer" }),
    });
    await fireEvent.click(ask);
    await waitFor(() => expect(ask).toBeEnabled());
    await fireEvent.click(ask);
    await waitFor(() => expect(ask).not.toBeInTheDocument());
    expect(send).toHaveBeenCalledTimes(2);
    expect(send).toHaveBeenLastCalledWith("review", translate("bots.profileHint.askMessage"));
    expect(send.mock.calls[1][1]).toContain("pontia profile create -h");
    expect(input).toHaveTextContent("My unfinished message");
  },
);

test("quick setup offers only enabled templates and hides when the first profile arrives", async () => {
  const sample = createSampleData();
  const clients = sample.agentClients.filter((client) => client.client_type === "codex");
  vi.spyOn(testDevice.api, "listAgentClients").mockResolvedValue(clients);
  const profiles = vi.spyOn(testDevice.api, "listAgentProfiles").mockResolvedValue([]);
  openChat();
  const region = await hint();
  expect(within(region).getByRole("button", { name: /Coder/ })).toBeEnabled();
  expect(within(region).queryByRole("button", { name: /Researcher/ })).toBeNull();
  profiles.mockResolvedValue(sample.agentProfiles);
  await testDevice.queryClient.invalidateQueries({
    queryKey: testDevice.agentProfileQueries.agentProfileKeys.all,
  });
  await waitFor(() => expect(region).not.toBeInTheDocument());
});

test("saves edits made while resolving a template's model and while the Bot becomes busy", async () => {
  const sample = createSampleData();
  const client = sample.agentClients.find((client) => client.client_type === "codex")!;
  vi.spyOn(testDevice.api, "listAgentClients").mockResolvedValue([client]);
  vi.spyOn(testDevice.api, "listAgentProfiles").mockResolvedValue([]);
  let resolveCatalog!: (catalog: AgentClientModels) => void;
  const catalog = new Promise<AgentClientModels>((resolve) => {
    resolveCatalog = resolve;
  });
  vi.spyOn(testDevice.api, "listAgentClientModels").mockReturnValue(catalog);
  const createProfile = vi
    .spyOn(testDevice.api, "createAgentProfile")
    .mockImplementation(async (input) => ({
      ...sample.agentProfiles[0],
      ...input,
    }));
  openChat();
  await fireEvent.click(within(await hint()).getByRole("button", { name: /Coder/ }));
  const dialog = within(await screen.findByRole("dialog"));
  const name = dialog.getByRole("textbox", { name: "Name", exact: true });
  expect(name).toHaveValue("Coder");
  await fireEvent.input(name, { target: { value: "Release Engineer" } });
  vi.mocked(testDevice.api.getBotMessages).mockResolvedValue({
    ...data,
    status: { kind: "processing" },
  });
  testDevice.connection.openEpoch.update((epoch) => (epoch ?? 0) + 1);
  await screen.findByText(translate("bots.processing"));
  resolveCatalog({
    version: client.version,
    fetched_at: Date.now(),
    models: [{ id: "local", name: "Local", description: "" }],
    default_model: "local",
  });
  const add = dialog.getByRole("button", { name: "Add", exact: true });
  await waitFor(() => expect(add).not.toHaveAttribute("aria-disabled", "true"));
  await fireEvent.click(add);
  await waitFor(() =>
    expect(createProfile).toHaveBeenCalledWith(
      expect.objectContaining({
        profile_id: "coder",
        name: "Release Engineer",
        client_type: "codex",
        model: "local",
      }),
    ),
  );
});

test("offers setup and the full catalog when an enabled client has no quick template", async () => {
  const client = createSampleData().agentClients.find((client) => client.client_type === "codex")!;
  vi.spyOn(testDevice.api, "listAgentClients").mockResolvedValue([
    { ...client, client_type: "acp", client_key: "kiro" },
  ]);
  vi.spyOn(testDevice.api, "listAgentProfiles").mockResolvedValue([]);
  openChat();
  const region = within(await hint());
  expect(region.getByRole("button", { name: "All templates" })).toBeEnabled();
  expect(region.getByRole("button", { name: /Ask Reviewer/ })).toBeEnabled();
  expect(region.queryByRole("button", { name: /Coder/ })).toBeNull();
});

test("opens a linked mobile workflow once and leaves a clean history entry underneath", async () => {
  history.replaceState({}, "", "?workflow=wf_mobile&keep=1");
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  const entries = history.length;
  openChat();
  await screen.findByRole("heading", { name: "Mobile release" });
  await fireEvent.click(screen.getByRole("button", { name: "Automation" }));
  expect(await screen.findByRole("tab", { name: "Workflows", selected: true })).toBeVisible();
  expect(location.search).toBe("?keep=1");
  expect(history.length).toBe(entries + 1);
  history.back();
  await waitFor(() => expect(history.state?.mobileLayer).toBeUndefined());
  expect(location.search).toBe("?keep=1");
});

test("a directory named like an image uses the mobile preview stack", async () => {
  const path = "/tmp/plots.png";
  vi.spyOn(testDevice.fileApi, "inspectPath")
    .mockResolvedValueOnce({
      kind: "directory",
      entries: [{ kind: "directory", path: path + "/draft", name: "draft" }],
      truncated: false,
    })
    .mockResolvedValueOnce({ kind: "directory", entries: [], truncated: false });
  openChat("review", {
    ...data,
    file_link_session: { session_id: "s", workspace: "/repo" },
    entries: [{ ...message, content: "[plots](/tmp/plots.png/)" }],
  });
  await fireEvent.click(await screen.findByRole("link", { name: /plots.png/ }));
  const draft = await screen.findByText("draft");
  const rootLayer = history.state.mobileLayer;
  expect(rootLayer).toBeTruthy();
  await fireEvent.click(draft);
  await screen.findByText("This folder is empty");
  expect(history.state.mobileLayer).not.toBe(rootLayer);
  await fireEvent.click(screen.getByRole("button", { name: "plots.png" }));
  await waitFor(() => expect(history.state.mobileLayer).toBe(rootLayer));
  await waitFor(() => expect(screen.queryByText("This folder is empty")).toBeNull());
});
