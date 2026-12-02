import { render, screen, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";
import { expect, test, vi } from "vitest";
import MarkdownFilePreview from "../../src/components/chat/MarkdownFilePreview.svelte";

const { highlightMarkdownCodeAsync } = vi.hoisted(() => ({
  highlightMarkdownCodeAsync: vi.fn(),
}));

vi.mock("../../src/lib/components/ai-elements/message/markdownHighlighterAsync", () => ({
  highlightMarkdownCodeAsync,
}));

test("shows frontmatter separately from the rendered Markdown body", () => {
  const { container } = render(MarkdownFilePreview, {
    props: {
      content: "---\ntitle: Release notes\ndraft: true\n---\n# Changes\n\nReady to ship.",
    },
  });

  const disclosure = screen.getByText("Frontmatter").closest("details");
  expect(disclosure).not.toHaveAttribute("open");
  expect(disclosure?.querySelector("pre")?.textContent).toBe("title: Release notes\ndraft: true");
  expect(screen.getByRole("heading", { name: "Changes" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Release notes" })).not.toBeInTheDocument();
  expect(container.querySelector("hr")).not.toBeInTheDocument();
});

test("renders ordinary Markdown without a frontmatter disclosure", () => {
  render(MarkdownFilePreview, { props: { content: "# Notes\n\n---\n\nDetails" } });

  expect(screen.queryByText("Frontmatter")).not.toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Notes" })).toBeInTheDocument();
  expect(document.querySelector("hr")).toBeInTheDocument();
});

test.each(["id", "name"])("renders an empty HTML %s anchor as a fragment target", (attribute) => {
  const { container } = render(MarkdownFilePreview, {
    props: { content: `<a ${attribute}="phase-3"></a>\n\nPhase three` },
  });

  expect(container.querySelector("#phase-3")).toBeEmptyDOMElement();
  expect(container).not.toHaveTextContent("<a");
});

test("keeps raw HTML with unsafe anchor attributes and scripts inert", () => {
  const { container } = render(MarkdownFilePreview, {
    props: {
      content:
        '<a id="phase-3" onclick="alert(1)" href="javascript:alert(1)"></a>\n\n<script>alert(1)</script>',
    },
  });

  expect(container.querySelector("[onclick], [href], script")).toBeNull();
});

test("reveals a large Markdown document across separate tasks", async () => {
  vi.useFakeTimers();
  const content = `First section\n\n${"Middle paragraph.\n\n".repeat(300)}Last section`;

  render(MarkdownFilePreview, { props: { content } });

  expect(screen.getByText("First section")).toBeInTheDocument();
  expect(screen.queryByText("Last section")).not.toBeInTheDocument();

  await vi.runAllTimersAsync();
  await tick();
  expect(screen.getByText("Last section")).toBeInTheDocument();
});

test("renders code immediately while syntax highlighting completes off the main thread", async () => {
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
      }
      callback: IntersectionObserverCallback;
      observe(target: Element) {
        this.callback(
          [{ isIntersecting: true, target } as IntersectionObserverEntry],
          this as unknown as IntersectionObserver,
        );
      }
      disconnect() {}
    },
  );
  let finishHighlight: (html: string) => void = () => {};
  highlightMarkdownCodeAsync.mockImplementationOnce(
    () =>
      new Promise<string>((resolve) => {
        finishHighlight = resolve;
      }),
  );

  const { container } = render(MarkdownFilePreview, {
    props: { content: "```sql\nSELECT * FROM teams;\n```" },
  });

  expect(container.querySelector("pre.shiki-fallback code")).toHaveTextContent(
    "SELECT * FROM teams;",
  );
  expect(highlightMarkdownCodeAsync).toHaveBeenCalledWith(
    "SELECT * FROM teams;",
    "sql",
    expect.any(AbortSignal),
  );

  finishHighlight('<pre class="shiki shiki-themes"><code>highlighted SQL</code></pre>');
  await waitFor(() =>
    expect(container.querySelector("pre.shiki-themes code")).toHaveTextContent("highlighted SQL"),
  );
});
