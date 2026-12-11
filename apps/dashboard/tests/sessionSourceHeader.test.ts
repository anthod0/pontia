import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import SessionConversation from "../src/lib/components/session-chat/SessionConversation.svelte";
import type { Schedule, SessionView } from "../src/api/types";
import { ApiError } from "../src/api/errors";
import { testDevice } from "./deviceFixture";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("$lib/navigation", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../src/lib/navigation")>()),
  navigate,
}));

const writeText = vi.fn(async () => undefined);

beforeEach(() => {
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([
    {
      bot_id: "bot_01JF9K7SCOUT",
      name: "Scout Prime",
      avatar_shape: "classic",
      avatar_color: "blue",
      description: null,
      client_type: "pi",
      client_key: "default",
      model: "default",
      reasoning_effort: null,
    },
  ]);
  const missing = () => Promise.reject(new ApiError("not found", "not_found", 404));
  vi.spyOn(testDevice.api, "getSession").mockImplementation((id) =>
    id === "sess_01JFB3HELPER"
      ? Promise.resolve({
          session_id: id,
          client_type: "pi",
          title: "Changelog draft",
        } as SessionView)
      : missing(),
  );
  vi.spyOn(testDevice.api, "getSchedule").mockImplementation((id) =>
    id === "sch_01JF8NIGHTLY"
      ? Promise.resolve({ workflow: { title: "Nightly repo digest" } } as Schedule)
      : missing(),
  );
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({
    topics: [{ id: "top_01JF9MCIWATCH", title: "ci-watch" }] as never,
    next_before: null,
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  navigate.mockReset();
  writeText.mockClear();
});

const src = (type: string, attrs: Record<string, string> = {}) =>
  `<source type="${type}"${Object.entries(attrs)
    .map(([k, v]) => ` ${k}="${v}"`)
    .join("")} />\n\n`;

const peer = src("bot", {
  sender_bot_id: "bot_01JF9K7SCOUT",
  sender_name: "Scout",
  sender_topic_id: "top_01JF9MCIWATCH",
  message_id: "pmsg_01JFC2B9M1RA",
  thread_id: "thr_01JFC0ZQ4P2C",
  hop: "1/6",
  reply: "pontia bot topic send --topic-id top_01JF9MCIWATCH --reply-to pmsg_01JFC2B9M1RA",
});

function renderUser(content: string) {
  return render(SessionConversation, {
    messages: [{ id: "user", role: "user", status: "sent", content }],
  });
}

const row = (container: HTMLElement) =>
  container.querySelector<HTMLElement>("[data-source-header-row]");
const toggle = () => screen.queryByTitle("Show source details");

test.each([
  ["user", src("user", { message_id: "msg_01JFB2K8Q3W7" }), "You", true],
  ["bot instruction", src("bot"), "Bot", false],
  ["bot peer from a Topic", peer, "Scout Prime", true],
  [
    "bot peer from Main",
    src("bot", { sender_bot_id: "bot_01JF9P2LEDGER", sender_name: "Ledger", hop: "2/6" }),
    "Ledger",
    true,
  ],
  ["unknown Bot without name", src("bot", { sender_bot_id: "missing" }), "Bot", true],
  ["sender name alone", src("bot", { sender_name: "Scout" }), "Bot", true],
  ["helper", src("helper", { session_id: "sess_01JFB3HELPER" }), "Helper", true],
  ["unresolved helper", src("helper", { session_id: "sess_01JFB9Q0ZK4M" }), "Helper", true],
  ["system notice", src("system_notification"), "System", false],
  [
    "Helper system notice",
    src("system_notification", { helper_session_id: "sess_01JFB3HELPER" }),
    "System",
    true,
  ],
  ["schedule", src("schedule", { schedule_id: "sch_01JF8NIGHTLY" }), "Schedule", true],
  ["dreaming", src("dreaming", { session_id: "sess_01JFD1DREAM" }), "Dreaming", true],
  ["workflow", src("workflow"), "Workflow", false],
])("shows the %s source above the message card", async (_, header, label, expandable) => {
  const { container } = renderUser(header + "Body **text**");
  await waitFor(() =>
    expect(row(container)?.textContent?.replace(/\s+/g, "")).toBe(label.replace(/\s+/g, "")),
  );
  const card = screen.getByText(/^Body/).closest('[data-chat-role="user"] > *')!;
  expect(card.textContent).not.toContain("<source");
  expect(card.contains(row(container))).toBe(false);
  expect(
    row(container)!.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(row(container)?.tagName).toBe(expandable ? "BUTTON" : "SPAN");
  expect(row(container)?.querySelector("path.shell") !== null).toBe(label === "Scout Prime");
  expect(screen.queryByRole("region", { name: "Source details" })).toBeNull();
});

test.each([
  [
    "helper",
    src("helper", { session_id: "sess_01JFB3HELPER" }),
    "Changelog draft",
    "/chat/sess_01JFB3HELPER",
  ],
  [
    "unresolved helper",
    src("helper", { session_id: "sess_01JFB9Q0ZK4M" }),
    "sess_01JFB9Q0ZK4M",
    "/chat/sess_01JFB9Q0ZK4M",
  ],
  [
    "dreaming",
    src("dreaming", { session_id: "sess_01JFD1DREAM" }),
    "sess_01JFD1DREAM",
    "/chat/sess_01JFD1DREAM",
  ],
  [
    "Helper notice",
    src("system_notification", { helper_session_id: "sess_01JFB3HELPER" }),
    "Changelog draft",
    "/chat/sess_01JFB3HELPER",
  ],
])("opens the %s source Session", async (_, header, name, path) => {
  renderUser(header + "Body");
  expect(screen.queryByRole("link")).toBeNull();
  await fireEvent.click(toggle()!);
  const link = await screen.findByRole("link", { name });
  expect(link).toHaveAttribute("href", expect.stringContaining(path));
  await fireEvent.click(link);
  expect(navigate).toHaveBeenCalledWith(path);
});

test("opens the source Schedule", async () => {
  renderUser(src("schedule", { schedule_id: "sch_01JF8NIGHTLY" }) + "Digest");
  expect(screen.queryByRole("link")).toBeNull();
  await fireEvent.click(toggle()!);
  const link = await screen.findByRole("link", { name: "Nightly repo digest" });
  expect(link).toHaveAttribute("href", expect.stringContaining("/schedules?id=sch_01JF8NIGHTLY"));
  await fireEvent.click(link);
  expect(navigate).toHaveBeenCalledWith("/schedules", { id: "sch_01JF8NIGHTLY" });
});

test("expands peer source details with resolved names and copyable values", async () => {
  const { container } = renderUser(peer + "CI is green.");
  expect(container.querySelector("[data-source-header-details]")).toBeNull();
  await fireEvent.click(toggle()!);
  const details = screen.getByRole("region", { name: "Source details" });
  const cells = [...details.children].map((cell) => cell.textContent?.trim());
  const labels = cells.filter((_, index) => index % 3 === 0);
  expect(labels).toEqual(["Bot", "Sender", "Topic", "Message", "Thread", "Hop", "Reply"]);
  expect(within(details).getByText("Scout")).toBeVisible();
  await waitFor(() => expect(within(details).getByText("ci-watch")).toBeVisible());
  expect(within(details).getByText(/^pontia bot topic send/)).toBeVisible();
  expect(screen.getByTitle("Hide source details")).toHaveAttribute("aria-expanded", "true");

  await fireEvent.click(within(details).getByRole("button", { name: "Copy Thread" }));
  expect(writeText).toHaveBeenCalledWith("thr_01JFC0ZQ4P2C");
  expect(await within(details).findByRole("button", { name: "Copied" })).toBeVisible();

  await fireEvent.click(screen.getByTitle("Hide source details"));
  expect(container.querySelector("[data-source-header-details]")).toBeNull();
});

test("formats the body as Markdown and copies the full message with its source header", async () => {
  const content =
    '<source type="user" message_id="msg_01JFB2K8Q3W7" />\r\n\r\n# title\n\n**bold**\n\n- list';
  renderUser(content);
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("title");
  expect(screen.getByText("bold", { selector: "strong" })).toBeVisible();
  expect(screen.queryByText(/<source/)).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: /^Copy user message/ }));
  expect(writeText).toHaveBeenCalledWith(content);
});

test("keeps plain user messages literal without a source header", () => {
  const content = "Keep **--legacy-route** in the notes.\nNo emoji.";
  const { container } = renderUser(content);
  expect(container.querySelector("[data-source-header]")).toBeNull();
  expect(container.querySelector(".whitespace-pre-wrap")?.textContent).toBe(content);
  expect(container.querySelector("strong")).toBeNull();
});
