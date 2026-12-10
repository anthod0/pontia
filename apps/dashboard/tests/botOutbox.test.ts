import { expect, test, vi } from "vitest";
import { BotOutbox } from "../src/features/bots/botOutbox.svelte";
import type { BotMessage } from "../src/api/types";

function message(id: string, content: string): BotMessage {
  return {
    id,
    content,
    kind: "user_input",
    created_at: "2026-01-01T00:00:00Z",
    status: "normal",
    no_reply: false,
  };
}

test("runs scopes independently and keeps a failed row ahead of the next successful send", async () => {
  const first = Promise.withResolvers<BotMessage>();
  const second = message("2", "two");
  const post = vi
    .fn()
    .mockReturnValueOnce(first.promise)
    .mockResolvedValueOnce(message("3", "topic"))
    .mockResolvedValueOnce(second);
  const delivered = vi.fn();
  const box = new BotOutbox(() => undefined, post, delivered);
  for (const [content, topic] of [
    ["one", null],
    ["two", null],
    ["topic", "t"],
  ] as const)
    box.send({ content, topic, quote: null }, content);
  await vi.waitFor(() => expect(delivered).toHaveBeenCalledTimes(1));
  expect(post.mock.calls.map(([item]) => item.content)).toEqual(["one", "topic"]);
  first.reject(new Error("Offline"));
  await vi.waitFor(() => expect(delivered).toHaveBeenCalledTimes(2));
  expect(box.withLocalRows([second], null)).toMatchObject([
    { content: "one", status: "failed", failure: { summary: "Offline" } },
    second,
  ]);
  expect(box.withLocalRows([], "t")).toEqual([]);
});

test("only matches the current identical send and gives the POST id precedence", async () => {
  const history = message("1", "same");
  const delivery = Promise.withResolvers<BotMessage>();
  const post = vi.fn().mockReturnValue(delivery.promise);
  const applied = vi.fn();
  const box = new BotOutbox(() => history, post, applied);
  box.send({ content: "same", quote: null, topic: null }, "same");
  const key = box.items[0].row.id;
  await vi.waitFor(() => expect(post).toHaveBeenCalledOnce());
  expect(box.observe(history, null)).toBe(false);
  expect(box.observe(message("2", "same"), "other")).toBe(false);
  expect(box.observe(message("2", "same"), null)).toBe(true);
  expect(box.key("2")).toBe(key);
  delivery.resolve(message("3", "same"));
  await vi.waitFor(() => expect(applied).toHaveBeenCalledOnce());
  expect(box.key("3")).toBe(key);
  expect(box.key("2")).toBe("2");
});
