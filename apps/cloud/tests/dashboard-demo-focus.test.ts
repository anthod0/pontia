import { expect, test } from "bun:test";
import { parse } from "svelte/compiler";
import { readdirSync, readFileSync } from "node:fs";

const components = new URL("../src/lib/components/dashboard-demo/", import.meta.url);

for (const file of readdirSync(components).filter((name) => name.endsWith(".svelte"))) {
  test(`${file} leaves focus on the demo window`, () => {
    const source = readFileSync(new URL(file, components), "utf8");
    expect(source).not.toMatch(/focus-within|\.focus\s*\(/);
    const { fragment } = parse(source, { modern: true });
    JSON.stringify(fragment, (_, node) => {
      if (node?.type !== "RegularElement" && node?.type !== "Component") return node;
      const attributes = node.attributes.map((attr: { start: number; end: number }) =>
        source.slice(attr.start, attr.end),
      );
      const tabIndex = attributes.find((attr: string) => /^tabindex\b/.test(attr));
      if (
        tabIndex ||
        /^(button|a|input|textarea|select|Button|Input|Tabs\.Content)$/.test(node.name)
      ) {
        expect(tabIndex, `<${node.name}> must stay out of the tab order`).toMatch(
          /^tabindex=(?:"-1"|'-1'|\{-1\})$/,
        );
      }
      expect(attributes.some((attr: string) => /^autofocus\b/.test(attr))).toBe(false);
      return node;
    });
  });
}

test("the demo window captures pointer focus before an inner control handles the click", () => {
  const hero = readFileSync(new URL("../HeroSection.svelte", components), "utf8");
  const pointerHandler = hero.match(/onpointerdowncapture=\{(\w+)\}/)?.[1];
  expect(pointerHandler).toBeDefined();
  const handler = hero.split(`function ${pointerHandler}(`)[1]?.split("\n\t}")[0];
  expect(handler).toContain("event.preventDefault()");
  expect(handler).toContain("demoWindow?.focus(");
  expect(hero).not.toMatch(/focus-within/);
});
