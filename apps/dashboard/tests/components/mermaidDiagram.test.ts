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

test("neutralizes classDef URLs before Mermaid draws in the live document", async () => {
  mermaid.render.mockResolvedValue({ svg: '<svg xmlns="http://www.w3.org/2000/svg"/>' });
  const source =
    "flowchart LR\nURL(Address) --> Image(Preview):::custom\nclassDef custom fill:url(https://outside.test/image),stroke:url(#line)";
  await renderMermaid(source, "light", new AbortController().signal);
  expect(mermaid.render.mock.calls[0][1]).toBe(
    source.replace("url(https://outside.test/image)", "none"),
  );
});

test("keeps local Mermaid styles while removing external CSS resources", async () => {
  mermaid.render.mockResolvedValue({
    svg: String.raw`<svg xmlns="http://www.w3.org/2000/svg">
      <style><![CDATA[
        @import "https://outside.test/theme.css";
        @font-face { font-family: test; src: url(//outside.test/font); }
        .custom { fill: URL( "https://outside.test/paint" ) !important; stroke: red; filter: url(#shadow); }
        .node { cursor: u\72l(/outside.cur), auto; }
        .image { background-image: image-set("outside.png" 1x); }
      ]]></style>
      <style>.edge { marker-end: url( '#arrow' ); }</style>
      <path style="fill: url( '#gradient' )" />
      <rect style="filter:url(//outside.test/filter)" />
    </svg>`,
  });

  const { svg } = await renderMermaid("flowchart LR\nA-->B", "light", new AbortController().signal);
  expect(svg).not.toMatch(/outside|@import|@font-face/i);
  expect(svg).toMatch(/stroke:\s*red/);
  expect(svg).toContain("#shadow");
  expect(svg).toContain("#arrow");
  expect(svg).toContain("#gradient");
});

test("rejects disguised CSS loads before creating the Mermaid stage", async () => {
  const source = "flowchart LR\nA:::custom\nclassDef custom fill:u\\72l(//outside.test/image)";
  await expect(renderMermaid(source, "light", new AbortController().signal)).rejects.toThrow(
    "Unsafe Mermaid CSS",
  );
  expect(mermaid.render).not.toHaveBeenCalled();
});
