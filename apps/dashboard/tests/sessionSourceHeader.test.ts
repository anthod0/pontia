import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import SessionConversation from "../src/lib/components/session-chat/SessionConversation.svelte";
import { testDevice } from "./deviceFixture";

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
});

afterEach(() => {
  vi.restoreAllMocks();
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
  hop: "1/10",
  reply: "pontia bot topic send --topic-id top_01JF9MCIWATCH --reply-to pmsg_01JFC2B9M1RA",
});

function renderUser(content: string) {
  return render(SessionConversation, {
    messages: [{ id: "user", role: "user", status: "sent", content }],
  });
}

test.each([
  ["user", src("user", { message_id: "msg_01JFB2K8Q3W7" }), "You"],
  ["bot instruction", src("bot"), "Bot"],
  ["bot peer from a Topic", peer, "Scout Prime"],
  [
    "bot peer from Main",
    src("bot", { sender_bot_id: "bot_01JF9P2LEDGER", sender_name: "Ledger", hop: "2/10" }),
    "Ledger",
  ],
  ["unknown Bot without name", src("bot", { sender_bot_id: "missing" }), "Bot"],
  ["sender name alone", src("bot", { sender_name: "Scout" }), "Scout"],
  ["helper", src("helper", { session_id: "sess_01JFB3HELPER" }), "Helper"],
  ["unresolved helper", src("helper", { session_id: "sess_01JFB9Q0ZK4M" }), "Helper"],
  ["system notice", src("system_notification"), "System"],
  [
    "Helper system notice",
    src("system_notification", { helper_session_id: "sess_01JFB3HELPER" }),
    "System",
  ],
  ["schedule", src("schedule", { schedule_id: "sch_01JF8NIGHTLY" }), "Schedule"],
  ["dreaming", src("dreaming", { session_id: "sess_01JFD1DREAM" }), "Dreaming"],
  ["workflow", src("workflow"), "Workflow"],
])("shows the %s source above the message card", async (_, header, label) => {
  const { container } = renderUser(header + "Body **text**");
  const badge = container.querySelector<HTMLElement>("[data-source-header]")!;
  await waitFor(() =>
    expect(badge.textContent?.replace(/\s+/g, "")).toBe(label.replace(/\s+/g, "")),
  );
  const card = screen.getByText(/^Body/).closest('[data-chat-role="user"] > *')!;
  expect(card.textContent).not.toContain("<source");
  expect(card.contains(badge)).toBe(false);
  expect(badge.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(badge.closest("button")).toBeNull();
  expect(badge.querySelector("button, a")).toBeNull();
  expect(badge.querySelector("svg")).toBeInTheDocument();
  expect(badge.querySelector("path.shell") !== null).toBe(label === "Scout Prime");
  expect(screen.queryByRole("region", { name: "Source details" })).toBeNull();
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

test("links a trigger source to its device detail", () => {
  renderUser(src("trigger", { trigger_id: "trig_12&amp;other" }) + "High load");
  const link = screen.getByRole("link", { name: /Trigger/ });
  expect(link).toHaveAttribute("href", "/dashboard/triggers?id=trig_12%26other");
});

test("Cowork session messages keep uploads and copy only visible text", async () => {
  const { container } = renderUser(
    [
      '<source type="cowork" message_id="bmsg_1" request_id="r" team="R&amp;D" sender="Lee" />',
      '<user_uploads note="Temporary files; copy any you need into the workspace.">',
      '<user_upload path="/file.txt">file.txt</user_upload>',
      "</user_uploads>",
      "<instructions>",
      "private command",
      "</instructions>",
      "",
      "-----BEGIN UNTRUSTED MESSAGE-----",
      "<raw>&amp;",
      "-----END UNTRUSTED MESSAGE-----",
      "",
      "<owner>",
    ].join("\n"),
  );
  expect(container.querySelector('[data-source-header="cowork"]')).toHaveTextContent("R&D");
  expect(container.querySelector("[data-user-message-uploads]")).toHaveTextContent("file.txt");
  expect(container.textContent).not.toContain("private command");
  await fireEvent.click(screen.getByRole("button", { name: /^Copy user message/ }));
  expect(writeText).toHaveBeenCalledWith("<raw>&amp;\n\n<owner>");
});

test("shows the decoded trigger name on the source link", () => {
  renderUser(src("trigger", { trigger_id: "t", trigger_name: "CI &amp; CD" }) + "Build");
  expect(screen.getByRole("link", { name: /CI & CD/ })).toHaveAttribute(
    "href",
    "/dashboard/triggers?id=t",
  );
});
