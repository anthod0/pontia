import { existsSync } from "node:fs";
import { expect, test } from "vitest";
import { cards, loadCatalog, presetInput } from "../src/pages/mcp/catalog";
import { languages } from "../src/lib/i18n";

test("catalog entries have unique IDs and endpoints, static icons and localized copy", async () => {
  expect(new Set(cards.map((card) => card.name)).size).toBe(cards.length);
  expect(new Set(cards.map((card) => card.url)).size).toBe(cards.length);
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

test("design apps use OAuth, including Canva with guided client credentials", async () => {
  const design = cards.filter((card) => card.category === "design");
  expect(design.map((card) => card.name)).toEqual([
    "fal",
    "framer",
    "mux",
    "runway",
    "spline",
    "vimeo",
    "canva",
  ]);
  for (const card of design) {
    expect(card.setup.kind).toBe(card.name === "canva" ? "guided_secret" : "oauth_auto");
    expect(presetInput(card, []).auth_mode).toBe("oauth");
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    for (const card of design) expect(copy.keywords[card.name]).toBeTruthy();
    expect(copy.guided.canva).toBeTruthy();
  }
});
