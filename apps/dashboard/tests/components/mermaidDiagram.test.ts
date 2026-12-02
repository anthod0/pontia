import { beforeEach, expect, test, vi } from "vitest";
import { renderMermaid } from "../../src/lib/components/ai-elements/message/mermaidDiagram";

const mermaid = vi.hoisted(() => ({
  initialize: vi.fn(),
  mermaidAPI: { defaultConfig: { secure: ["securityLevel"] } },
  render: vi.fn(),
}));

vi.mock("mermaid", () => ({ default: mermaid }));

beforeEach(() => {
  mermaid.initialize.mockClear();
  mermaid.render.mockReset();
});

test("renders the neutral theme and sanitizes inline SVG", async () => {
  mermaid.render.mockResolvedValue({
    svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50" onload="alert(1)">
      <script>alert(1)</script>
      <a href="javascript:alert(1)"><text>unsafe</text></a>
      <path id="arrow" />
      <use href="#arrow" />
    </svg>`,
  });

  const result = await renderMermaid("flowchart LR\nA-->B", "light", new AbortController().signal);

  expect(mermaid.initialize).toHaveBeenCalledWith(
    expect.objectContaining({
      htmlLabels: false,
      look: "neo",
      securityLevel: "strict",
      theme: "neutral",
    }),
  );
  expect(result.svg).not.toContain("<script");
  expect(result.svg).not.toContain("onload");
  expect(result.svg).not.toContain("javascript:");
  expect(result.svg).toContain('href="#arrow"');
});

test("uses the neo dark theme for the dark dashboard theme", async () => {
  mermaid.render.mockResolvedValue({
    svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50"></svg>',
  });

  await renderMermaid("flowchart LR\nA-->B", "dark", new AbortController().signal);

  expect(mermaid.initialize).toHaveBeenCalledWith(expect.objectContaining({ theme: "neo-dark" }));
});
