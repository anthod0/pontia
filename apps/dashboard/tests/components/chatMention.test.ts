import { render } from "@testing-library/svelte";
import { expect, test } from "vitest";
import { avatarColors, avatarShapes } from "../../src/components/bots/avatar";
import { chatMentionContext, readMention } from "../../src/lib/chatMention";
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

test.each([false, true])(
  "renders bare and backtick-wrapped mentions with markdown=%s",
  (markdown) => {
    const content =
      "Hi [bot:小明] [topic:Release notes] `[bot:example]` ``[topic:标题]``\n\n```txt\n[topic:hidden]\n```";
    const { container } = render(MessageResponse, { content, markdown });
    expect(
      [...container.querySelectorAll("[data-mention]")].map((node) => [
        node.getAttribute("data-mention"),
        node.textContent,
      ]),
    ).toEqual([
      ["bot", "小明"],
      ["topic", "#Release notes"],
      ["bot", "example"],
      ["topic", "#标题"],
    ]);
    expect(container.textContent).toContain("Hi 小明 #Release notes example #标题");
    expect(container.textContent).toContain("[topic:hidden]");
  },
);

test.each([false, true])("keeps literal examples intact with markdown=%s", (markdown) => {
  const content = [
    "\\[bot:x] `\\[topic:y]` `foo [bot:x] bar` `[topic:y] suffix` `[bot: x]`",
    "    `[topic:sample]`",
    "```txt\n`[bot:hidden]`\n```",
    "`[bot:real]`",
  ].join("\n\n");
  const { container } = render(MessageResponse, { content, markdown });
  expect([...container.querySelectorAll("[data-mention]")].map((node) => node.textContent)).toEqual(
    ["real"],
  );
  if (markdown) {
    expect(container.querySelectorAll("pre")).toHaveLength(2);
    expect([...container.querySelectorAll("p code")].map((node) => node.textContent)).toEqual([
      "\\[topic:y]",
      "foo [bot:x] bar",
      "[topic:y] suffix",
      "[bot: x]",
    ]);
  } else {
    expect(container.textContent).toBe(content.replace("`[bot:real]`", "real"));
  }
});

test.each([false, true])("leaves file previews literal with markdown=%s", (markdown) => {
  const content = "[bot:x] `[topic:y]`";
  const { container } = render(MessageResponse, { content, markdown, filePreview: true });
  expect(container.querySelector("[data-mention]")).toBeNull();
  expect(container.textContent).toContain(markdown ? "[bot:x] [topic:y]" : content);
});

test("plain text keeps escaped, indented and fenced examples literal", () => {
  const content = "\\[bot:x]\n\n    [topic:sample]\n\n~~~\n[bot:x]\n~~~\n[bot:real]\n```\n[bot:y]";
  const { container } = render(MessageResponse, { content });
  expect(container.querySelectorAll("[data-mention]")).toHaveLength(1);
  expect(container.textContent).toBe(content.replace("[bot:real]", "real"));
});

test.each([false, true])("matches mentions by kind and name with markdown=%s", (markdown) => {
  const mentions = [
    {
      kind: "topic",
      name: "Atlas",
      bot: { name: "Luna", avatar_shape: "cloud", avatar_color: "purple" },
    },
    {
      kind: "bot",
      name: "Atlas",
      bot: { name: "Atlas", avatar_shape: "ghost", avatar_color: "green" },
    },
  ];
  const { container } = render(MessageResponse, {
    props: { content: "[bot:Atlas] [topic:Atlas] [bot:Missing] [topic:Missing]", markdown },
    context: new Map([[chatMentionContext, () => mentions]]),
  });
  const [bot, topic, missingBot, missingTopic] = container.querySelectorAll("[data-mention]");
  expect(bot.querySelector("path")?.getAttribute("d")).toBe(avatarShapes.ghost);
  expect(bot.querySelector("path")?.getAttribute("fill")).toBe(avatarColors.green);
  expect(bot.textContent).toBe("Atlas");
  expect(topic.textContent).toBe("Luna #Atlas");
  expect(topic.querySelector("path")?.getAttribute("d")).toBe(avatarShapes.cloud);
  expect(topic.querySelector("path")?.getAttribute("fill")).toBe(avatarColors.purple);
  expect(missingBot.querySelector("path")?.getAttribute("d")).toBe(avatarShapes.classic);
  expect(missingTopic.textContent).toBe("#Missing");
  expect(missingTopic.querySelector("svg")).toBeNull();
});
