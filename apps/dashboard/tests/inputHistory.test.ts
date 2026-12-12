import { expect, test } from "vitest";
import { createInputHistory } from "../src/features/chat/inputHistory";

function recallAll(device = "device") {
  const history = createInputHistory(device, "new");
  const values: string[] = [];
  for (;;) {
    const next = history.navigate(
      new KeyboardEvent("keydown", { key: "ArrowUp" }),
      values.at(-1) ?? "",
      () => true,
    );
    if (next === undefined) return values;
    values.push(next);
  }
}

test("persists the latest 30 inputs including the unsent slot", () => {
  const input = createInputHistory("device", "bot:one");
  const messages = Array.from({ length: 32 }, (_, i) => String(i));
  for (const message of messages) input.sent(message);
  input.blur("unfinished");
  expect(recallAll()).toEqual(["unfinished", ...messages.slice(-29).reverse()]);
  expect(recallAll("other device")).toEqual([]);
});

test("moves each draft to the top on blur and replaces only its own slot on send", () => {
  const session = createInputHistory("device", "session:one");
  const bot = createInputHistory("device", "bot:two");
  session.sent("earlier");
  session.blur("partial");
  bot.blur("Bot draft");
  session.blur("more");
  session.blur("more");
  expect(recallAll()).toEqual(["more", "Bot draft", "earlier"]);
  session.sent("final");
  session.sent("final");
  expect(recallAll()).toEqual(["final", "Bot draft", "earlier"]);
  bot.sent("Bot draft");
  expect(recallAll()).toEqual(["Bot draft", "final", "earlier"]);
});

test("blank submissions clear the draft slot without caching attachment-only input", () => {
  const history = createInputHistory("device", "new");
  history.sent("first");
  history.blur("partial");
  history.sent("");
  history.blur("  ");
  expect(recallAll()).toEqual(["first"]);
});

test("masks all matches before writing drafts, sent messages and previous history", () => {
  const key = "pontia.inputHistory:device";
  const secret = "sk-0123456789abcdefghijkl";
  const token = "ghp_abcdefghijkl0123456789";
  localStorage.setItem(key, JSON.stringify([{ text: "old " + token }]));
  const history = createInputHistory("device", "reply:one");
  const draft = "🔑 token=" + secret + ".abc " + token + " 完";
  history.blur(draft);
  expect(JSON.parse(localStorage.getItem(key)!)).toEqual([
    { text: "🔑 token=******* ******* 完", draft: "reply:one" },
    { text: "old *******" },
  ]);
  history.sent("sent " + secret, draft);
  expect(localStorage.getItem(key)).not.toContain(secret);
  expect(recallAll()).toEqual(["🔑 token=******* ******* 完", "sent *******", "old *******"]);
});
