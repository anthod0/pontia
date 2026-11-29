import { testDevice } from "./deviceFixture";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import SessionInteractions from "../src/components/chat/SessionInteractions.svelte";
import type { DashboardStreamEvent, Interaction } from "../src/api/types";
import { ApiError } from "../src/api/errors";
const { sseStatus } = testDevice.connection;

const mocks = vi.hoisted(() => ({
  list: vi.fn(),
  respond: vi.fn(),
  get: vi.fn(),
  toastError: vi.fn(),
  listener: null as null | ((event: DashboardStreamEvent) => void),
}));
vi.mock("svelte-sonner", () => ({
  toast: { error: mocks.toastError, dismiss: vi.fn() },
}));
vi.mock("../src/api/client", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = {
    listPendingInteractions: mocks.list,
    respondInteraction: mocks.respond,
    getInteraction: mocks.get,
  };
  return {
    ...original,
    ...mocked,
    createApi: (device) => ({ ...original.createApi(device), ...mocked }),
  };
});
vi.mock("../src/services/eventStream", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = {
    subscribeDashboardEvents: (listener: (event: DashboardStreamEvent) => void) => {
      mocks.listener = listener;
      return () => {
        mocks.listener = null;
      };
    },
  };
  return {
    ...original,
    ...mocked,
    createEvents: (device) => ({ ...original.createEvents(device), ...mocked }),
  };
});

function interaction(): Interaction {
  return {
    interaction_id: "choice-1",
    session_id: "session-1",
    turn_id: null,
    type: "choice",
    state: "pending",
    title: "<img src=x onerror=alert(1)>",
    description: "<script>bad()</script>",
    options: [
      { key: "execute-once", label: "Proceed now", intent: "positive" },
      { key: "skip-operation", label: "Skip", intent: "negative" },
    ],
    response: null,
    requested_at: "2026-10-13T00:00:00Z",
    resolved_at: null,
  };
}
beforeEach(() => {
  vi.clearAllMocks();
  sseStatus.set("closed");
  mocks.list.mockResolvedValue([interaction()]);
});
afterEach(() => {
  sseStatus.set("closed");
});

test("renders untrusted text safely and submits only the selected arbitrary option key once", async () => {
  let resolve!: (value: Interaction) => void;
  mocks.respond.mockReturnValue(
    new Promise<Interaction>((done) => {
      resolve = done;
    }),
  );
  const { container } = render(SessionInteractions, { sessionId: "session-1" });
  const button = await screen.findByRole("button", { name: "Proceed now" });
  expect(container.querySelector("img, script")).toBeNull();
  await fireEvent.click(button);
  expect(button).toBeDisabled();
  expect(screen.getByRole("region")).toHaveAttribute("aria-busy", "true");
  expect(mocks.respond).toHaveBeenCalledExactlyOnceWith("session-1", "choice-1", {
    option_key: "execute-once",
  });
  const other = {
    ...interaction(),
    interaction_id: "choice-2",
    title: "Another request",
    options: [],
  };
  mocks.list.mockResolvedValue([interaction(), other]);
  mocks.listener?.({ kind: "interactions_resync" });
  await screen.findByRole("button", { name: "Next item" });
  expect(button).toBeDisabled();

  resolve({ ...interaction(), state: "resolved", response: { option_key: "execute-once" } });
  await screen.findByText("Another request");
  mocks.list.mockResolvedValue([interaction()]);
  mocks.listener?.({ kind: "interactions_resync" });
  await waitFor(() => expect(screen.queryByText("Another request")).toBeNull());
  expect(screen.queryByRole("region")).toBeNull();
});

test("a conflicting response re-reads the authoritative interaction and disables further choices", async () => {
  mocks.respond.mockRejectedValue(new ApiError("Conflict", "interaction_expired", 409));
  mocks.get.mockResolvedValue({ ...interaction(), state: "expired" });
  render(SessionInteractions, { sessionId: "session-1" });
  await fireEvent.click(await screen.findByRole("button", { name: "Skip" }));
  await waitFor(() => expect(mocks.get).toHaveBeenCalledWith("session-1", "choice-1"));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Skip" })).toBeNull());
});

test("refreshes pending choices on notifications, reconnect and page visibility restoration", async () => {
  render(SessionInteractions, { sessionId: "session-1" });
  await screen.findByRole("button", { name: "Skip" });
  mocks.list.mockResolvedValue([]);
  mocks.listener?.({
    kind: "interaction_changed",
    session_id: "session-1",
    interaction_id: "choice-1",
  });
  await waitFor(() => expect(screen.queryByRole("button", { name: "Skip" })).toBeNull());
  mocks.list.mockResolvedValue([interaction()]);
  sseStatus.set("open");
  await screen.findByRole("button", { name: "Skip" });
  mocks.list.mockResolvedValue([]);
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Skip" })).toBeNull());
});

test("suppresses offline refresh errors and reports repeated failures once after reconnect", async () => {
  mocks.list.mockRejectedValue(new ApiError("Not Found", "request_failed", 404));
  render(SessionInteractions, { sessionId: "session-1" });
  await waitFor(() => expect(mocks.list).toHaveBeenCalledTimes(1));
  expect(mocks.toastError).not.toHaveBeenCalled();

  sseStatus.set("open");
  await waitFor(() => expect(mocks.toastError).toHaveBeenCalledTimes(1));
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => expect(mocks.list).toHaveBeenCalledTimes(3));
  expect(mocks.toastError).toHaveBeenCalledTimes(1);

  mocks.list.mockResolvedValue([interaction()]);
  document.dispatchEvent(new Event("visibilitychange"));
  await screen.findByRole("button", { name: "Skip" });

  mocks.list.mockRejectedValue(new ApiError("Not Found", "request_failed", 404));
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => expect(mocks.toastError).toHaveBeenCalledTimes(2));
});

test("notifies on a failed response and lets the user retry the pending choice", async () => {
  const response = Promise.withResolvers<Interaction>();
  mocks.respond.mockReturnValueOnce(response.promise);
  render(SessionInteractions, { sessionId: "session-1" });
  await fireEvent.click(await screen.findByRole("button", { name: "Skip" }));
  mocks.list.mockResolvedValue([
    {
      ...interaction(),
      interaction_id: "choice-2",
      title: "Another request",
      options: [],
    },
  ]);
  mocks.listener?.({ kind: "interactions_resync" });
  await screen.findByRole("button", { name: "Next item" });
  expect(screen.getByRole("button", { name: "Skip" })).toBeDisabled();
  response.reject(new Error("Response failed"));
  await waitFor(() => expect(mocks.toastError).toHaveBeenCalledTimes(1));
  expect(screen.getByRole("button", { name: "Skip" })).toBeEnabled();

  mocks.respond.mockResolvedValue({
    ...interaction(),
    state: "resolved",
    response: { option_key: "skip-operation" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Skip" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Skip" })).toBeNull());
});

test("keeps the authoritative conflict outcome when pending refresh races with its read", async () => {
  let resolve!: (value: Interaction) => void;
  mocks.respond.mockRejectedValue(new ApiError("Conflict", "interaction_expired", 409));
  mocks.get.mockReturnValue(
    new Promise<Interaction>((done) => {
      resolve = done;
    }),
  );
  render(SessionInteractions, { sessionId: "session-1" });
  await fireEvent.click(await screen.findByRole("button", { name: "Skip" }));
  await waitFor(() => expect(mocks.get).toHaveBeenCalledWith("session-1", "choice-1"));
  mocks.list.mockResolvedValue([]);
  mocks.listener?.({
    kind: "interaction_changed",
    session_id: "session-1",
    interaction_id: "choice-1",
  });
  await waitFor(() => expect(mocks.list).toHaveBeenCalledTimes(2));
  expect(screen.getByRole("button", { name: "Skip" })).toBeDisabled();
  resolve({ ...interaction(), state: "expired" });
  await waitFor(() => expect(mocks.toastError).toHaveBeenCalledTimes(1));
  mocks.list.mockResolvedValue([
    interaction(),
    { ...interaction(), interaction_id: "choice-2", title: "Another request", options: [] },
  ]);
  mocks.listener?.({ kind: "interactions_resync" });
  await screen.findByText("Another request");
  expect(screen.queryByText(interaction().title)).toBeNull();
});

test("submits a long permission scope by its option key", async () => {
  const option = {
    key: "allow_always",
    label: "Always allow in this session: Bash(npm run integration --workspace apps/dashboard)",
    intent: "positive" as const,
  };
  const pending = interaction();
  pending.options.splice(1, 0, option);
  mocks.list.mockResolvedValue([pending]);
  mocks.respond.mockResolvedValue({
    ...pending,
    state: "resolved",
    response: { option_key: option.key },
  });
  render(SessionInteractions, { sessionId: "session-1" });
  await fireEvent.click(await screen.findByRole("button", { name: option.label }));
  expect(mocks.respond).toHaveBeenCalledExactlyOnceWith("session-1", "choice-1", {
    option_key: "allow_always",
  });
});

test("number keys select list choices only inside the desktop tray and outside text fields", async () => {
  mocks.list.mockResolvedValue([{ ...interaction(), allows_custom_text: true }]);
  mocks.respond.mockResolvedValue(interaction());
  render(SessionInteractions, { sessionId: "session-1" });
  const tray = await screen.findByRole("region");
  await fireEvent.keyDown(document.body, { key: "1" });
  await fireEvent.click(screen.getByRole("button", { name: "Other answer…" }));
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "2" });
  expect(mocks.respond).not.toHaveBeenCalled();
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
  tray.focus();
  await fireEvent.keyDown(tray, { key: "2" });
  expect(mocks.respond).toHaveBeenCalledExactlyOnceWith("session-1", "choice-1", {
    option_key: "skip-operation",
  });
});

test("submits checked keys and an additional answer together", async () => {
  mocks.list.mockResolvedValue([
    { ...interaction(), type: "multi_select", allows_custom_text: true },
  ]);
  render(SessionInteractions, { sessionId: "session-1" });
  const submit = await screen.findByRole("button", { name: /Submit/ });
  expect(submit).toBeDisabled();
  await fireEvent.click(screen.getByRole("checkbox", { name: "Proceed now" }));
  await fireEvent.click(screen.getByRole("button", { name: "Other answer…" }));
  const input = screen.getByRole("textbox");
  await fireEvent.input(input, { target: { value: "also lint" } });
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(mocks.respond).toHaveBeenCalledExactlyOnceWith("session-1", "choice-1", {
    option_keys: ["execute-once"],
    custom_text: "also lint",
  });
});

test("submits multiline text on Enter and leaves Shift+Enter available for line breaks", async () => {
  mocks.list.mockResolvedValue([{ ...interaction(), type: "text", options: [] }]);
  render(SessionInteractions, { sessionId: "session-1" });
  const input = await screen.findByRole("textbox");
  await fireEvent.input(input, { target: { value: "First\nSecond" } });
  await fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
  expect(mocks.respond).not.toHaveBeenCalled();
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(mocks.respond).toHaveBeenCalledExactlyOnceWith("session-1", "choice-1", {
    text: "First\nSecond",
  });
});
