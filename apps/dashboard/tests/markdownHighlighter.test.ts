import { expect, test } from "vitest";
import {
  highlightCodeLines,
  highlightMarkdownCode,
} from "../src/lib/components/ai-elements/message/markdownHighlighter";

const typescript = `// explain the value
const answer: number = 42;
function greet(name: string) { return "Hello, " + name; }`;

test("emits light and dark syntax themes for Markdown code blocks", () => {
  const html = highlightMarkdownCode(typescript, "typescript");

  expect(html).toContain("shiki-themes");
  expect(html).toContain("pontia-dark");
  expect(html).toContain("--shiki-dark:");
  expect(html).toContain("// explain the value");
  expect(html).toContain("answer");
  expect(html).toContain("42");
  expect(html).toContain("Hello, ");
});

test("emits dark-theme token metadata for file and diff lines", () => {
  const lines = highlightCodeLines(typescript, "typescript");

  expect(lines).not.toBeNull();
  expect(lines).toHaveLength(3);
  for (const line of lines!) expect(line).toContain("--shiki-dark:");
});
