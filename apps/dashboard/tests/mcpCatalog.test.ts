import { existsSync } from "node:fs";
import { expect, test } from "vitest";
import { cards, loadCatalog } from "../src/pages/mcp/catalog";
import { languages } from "../src/lib/i18n";

test("catalog entries have unique IDs and endpoints, static icons and localized copy", async () => {
  expect(new Set(cards.map((card) => card.name)).size).toBe(cards.length);
  expect(new Set(cards.map((card) => card.key)).size).toBe(cards.length);
  for (const card of cards) {
    expect(new URL(card.url).protocol).toBe("https:");
    expect(existsSync(`public/mcp-icons/${card.name}.svg`)).toBe(true);
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    for (const card of cards) {
      expect(copy.descriptions[card.name]).toBeTruthy();
      expect(copy[card.category]).toBeTruthy();
    }
  }
});
