import { expect, test } from "bun:test";
import { bots, sessions, savedMessages } from "../src/lib/components/dashboard-demo/mockData";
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
  const [bot] = bots;
  const { topics } = bot;
  expect(savedMessages(bot, "Todo").map((item) => item.thread.title)).toEqual([
    "Atlas",
    "Directory layout",
  ]);
  expect(savedMessages(topics[1], "Todo")).toEqual([]);
  expect(savedMessages(topics[1], "Bookmarks").map((item) => item.thread.title)).toEqual([
    "Keyboard navigation",
  ]);
});

test("the standalone Bot only lists its own saved messages", () => {
  const standalone = bots.find((bot) => !bot.topics.length)!;
  expect(savedMessages(standalone, "Todo").map((item) => item.thread)).toEqual([standalone]);
  expect(savedMessages(standalone, "Bookmarks")).toEqual([]);
});

test("five selectable sessions cover distinct workspaces and stages of work", () => {
  expect(sessions).toHaveLength(5);
  expect(new Set(sessions.map((session) => session.title)).size).toBe(5);
  expect(new Set(sessions.map((session) => session.workspace)).size).toBeGreaterThan(1);
  expect(new Set(sessions.map((session) => session.status))).toEqual(
    new Set(["Working", "Waiting for input", "Completed"]),
  );
});
