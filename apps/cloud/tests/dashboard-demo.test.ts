import { expect, test } from "bun:test";
import { ConversationFlow } from "../src/lib/components/dashboard-demo/conversationFlow";
import { bots, sessions } from "../src/lib/components/dashboard-demo/mockData";
import { inlineTokens, markdownBlocks } from "../src/lib/components/dashboard-demo/text";

test("chat links distinguish a workspace file from a localhost preview", () => {
  expect(
    inlineTokens("[notes](notes/check.md) or [Atlas](http://localhost:5173/projects)"),
  ).toEqual([
    { kind: "link", value: "notes", path: "notes/check.md" },
    { kind: "text", value: " or " },
    { kind: "preview", value: "Atlas", url: "http://localhost:5173/projects" },
  ]);
});

test("Markdown keeps fenced text literal and resumes parsing after the closing fence", () => {
  expect(
    markdownBlocks(
      [
        "## Results",
        "- one",
        "- two",
        "",
        "```sh",
        "# comment",
        "- literal",
        "```",
        "|A|B|",
        "|---|---|",
        "|1|2|",
        "> Done",
        "Next",
      ].join("\n"),
    ),
  ).toEqual([
    { kind: "h2", text: "Results" },
    { kind: "ul", items: ["one", "two"] },
    { kind: "code", language: "sh", code: "# comment\n- literal" },
    { kind: "table", head: ["A", "B"], rows: [["1", "2"]] },
    { kind: "quote", text: "Done" },
    { kind: "p", text: "Next" },
  ]);
});

test("saved messages follow the selected topic and aggregate in the Bot stream", () => {
  const flow = new ConversationFlow();
  const [bot] = bots;
  const { topics } = bot;
  expect(flow.saved(bot, "Todo").map((item) => item.thread.title)).toEqual([
    "Atlas",
    "Directory layout",
  ]);
  expect(flow.saved(topics[1], "Todo")).toEqual([]);
  expect(flow.saved(topics[1], "Bookmarks").map((item) => item.thread.title)).toEqual([
    "Keyboard navigation",
  ]);
});

test("the standalone Bot only lists its own saved messages", () => {
  const flow = new ConversationFlow();
  const standalone = bots.find((bot) => !bot.topics.length)!;
  expect(flow.saved(standalone, "Todo").map((item) => item.thread)).toEqual([standalone]);
  expect(flow.saved(standalone, "Bookmarks")).toEqual([]);
});

test("five selectable sessions cover distinct workspaces and stages of work", () => {
  expect(sessions).toHaveLength(5);
  expect(new Set(sessions.map((session) => session.title)).size).toBe(5);
  expect(new Set(sessions.map((session) => session.workspace)).size).toBeGreaterThan(1);
  expect(new Set(sessions.map((session) => session.status))).toEqual(
    new Set(["Working", "Waiting for input", "Completed"]),
  );
});

test("every script opens halfway through and prefills its next user message", () => {
  const flow = new ConversationFlow();
  for (const thread of [...bots, ...bots.flatMap((bot) => bot.topics), ...sessions]) {
    expect(thread.turns.length).toBeGreaterThanOrEqual(2);
    const view = flow.view(thread);
    expect(view.messages).toEqual(thread.messages);
    expect(view.messages.length).toBe(thread.turns.length * 2);
    expect(view.prompt).toBe(thread.turns[0].prompt.text);
  }
});

test("sending while switching threads preserves each reply and stops at the end", async () => {
  const flow = new ConversationFlow();
  const [atlas, clover] = bots;
  const { promise, resolve } = Promise.withResolvers<void>();
  const sending = flow.send(atlas, () => promise);
  expect(flow.view(atlas).messages.at(-1)).toEqual(atlas.turns[0].prompt);
  expect(flow.view(atlas).pending).toBe(true);
  expect(flow.view(atlas).prompt).toBe("");
  await flow.send(atlas, () => Promise.reject(new Error("duplicate send")));
  expect(flow.view(clover).messages).toEqual(clover.messages);
  await flow.send(clover, () => Promise.resolve());
  resolve();
  await sending;
  expect(flow.view(atlas).messages.at(-1)).toEqual(atlas.turns[0].reply);
  expect(flow.view(atlas).prompt).toBe(atlas.turns[1].prompt.text);
  await flow.send(atlas, () => Promise.resolve());
  expect(flow.view(atlas).prompt).toBe("");
  expect(flow.view(atlas).pending).toBe(false);
  await flow.send(atlas, () => Promise.reject(new Error("completed script sent again")));
  expect(flow.view(atlas).messages.slice(-2)).toEqual([
    atlas.turns[1].prompt,
    atlas.turns[1].reply,
  ]);
  expect(flow.view(clover).prompt).toBe(clover.turns[1].prompt.text);
});
