import { expect, test } from "vitest";
import { BotOrder } from "../src/features/bots/botOrder";
import type { Bot } from "../src/api/types";

function bot(bot_id: string): Bot {
  return {
    bot_id,
    name: bot_id,
    avatar_shape: "classic",
    avatar_color: "blue",
    description: null,
    client_type: "pi",
    client_key: "default",
    model: "test",
    reasoning_effort: null,
  };
}

test("restores a device's order, prunes deleted Bots and appends new Bots in API order", () => {
  const initial = ["a", "b", "c"].map(bot);
  const order = new BotOrder("device-a");
  order.move(initial, "a", "c", true);
  expect(new BotOrder("device-b").sorted(initial)).toEqual(initial);
  const restored = new BotOrder("device-a");
  expect(restored.sorted(initial).map((bot) => bot.bot_id)).toEqual(["b", "c", "a"]);
  const updated = ["a", "c", "d", "e"].map(bot);
  restored.prune(updated);
  expect(new BotOrder("device-a").sorted([...updated, bot("b")]).map((bot) => bot.bot_id)).toEqual([
    "c",
    "a",
    "d",
    "e",
    "b",
  ]);
});

test("reordering active Bots preserves the archived Bot's position", () => {
  const order = new BotOrder("archive");
  const bots = ["a", "b", "c"].map(bot);
  order.move(bots, "b", "a", true);
  order.move([bots[0], bots[2]], "c", "a", false);
  expect(order.sorted(bots).map((row) => row.bot_id)).toEqual(["c", "b", "a"]);
});
