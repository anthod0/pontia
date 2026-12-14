import { render } from "@testing-library/svelte";
import { expect, test } from "vitest";
import { readMention } from "../../src/lib/chatMention";
import MessageResponse from "../../src/lib/components/ai-elements/message/message-response.svelte";

test.each([
  "[user:a]",
  "[bot:]",
  "[bot: a]",
  "[topic: ]",
  "[topic:a\nb]",
  "[bot:x[y]]",
  "[topic:name](url)",
  "[bot:unclosed",
])("rejects malformed or unrelated syntax %s", (source) => {
  expect(readMention(source)).toBeUndefined();
});

test.each([false, true])("renders both mention kinds outside code with markdown=%s", (markdown) => {
  const content =
    "Hi [bot:小明] [topic:Release notes] `[bot:example]`\n\n```txt\n[topic:hidden]\n```";
  const { container } = render(MessageResponse, { content, markdown });
  expect(
    [...container.querySelectorAll("[data-mention]")].map((node) => [
      node.getAttribute("data-mention"),
      node.textContent,
    ]),
  ).toEqual([
    ["bot", "@小明"],
    ["topic", "@Release notes"],
  ]);
  expect(container.textContent).toContain("[bot:example]");
  expect(container.textContent).toContain("[topic:hidden]");
});

test("plain text keeps escaped, indented and fenced examples literal", () => {
  const content = "\\[bot:x]\n\n    [topic:sample]\n\n~~~\n[bot:x]\n~~~\n[bot:real]\n```\n[bot:y]";
  const { container } = render(MessageResponse, { content });
  expect(container.querySelectorAll("[data-mention]")).toHaveLength(1);
  expect(container.textContent).toBe(content.replace("[bot:real]", "@real"));
});
