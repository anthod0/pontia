import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { expect, test } from "vitest";
import MessageResponse from "../../src/lib/components/ai-elements/message/message-response.svelte";

test("markdown links open in a new tab without exposing the opener", async () => {
  render(MessageResponse, {
    props: {
      content: "Read the [docs](https://example.com/docs).",
      markdown: true,
    },
  });

  const link = screen.getByRole("link", { name: /docs/i });

  await waitFor(() => {
    expect(link).toHaveAttribute("target", "_blank");
  });
  expect(link).toHaveAttribute("rel", "noopener noreferrer");
});

test("renders HTML line break variants inside Markdown tables", () => {
  const { container } = render(MessageResponse, {
    props: {
      content: [
        "| Variant | Value |",
        "| --- | --- |",
        "| paired | first<br></br>second |",
        "| bare | first<br>second |",
        "| compact | first<br/>second |",
        "| spaced | first<br />second |",
      ].join("\n"),
      markdown: true,
    },
  });

  const cells = container.querySelectorAll("tbody td:nth-child(2)");
  expect(cells).toHaveLength(4);
  for (const cell of cells) {
    expect(cell).toHaveTextContent("firstsecond");
    expect(cell.querySelectorAll("br")).toHaveLength(1);
  }
});

test("allows line breaks without creating executable elements from other raw HTML", () => {
  const { container } = render(MessageResponse, {
    props: {
      content:
        'safe<br style="background-image:url(https://example.com/pixel.png)" class="custom" id="injected" onclick="alert(1)">break<img src="x" onerror="alert(1)"><script>alert("unsafe")</script>',
      markdown: true,
    },
  });

  const lineBreak = container.querySelector("br");
  expect(lineBreak).toBeInTheDocument();
  expect(lineBreak?.getAttributeNames()).toEqual([]);
  expect(container.querySelector("img")).not.toBeInTheDocument();
  expect(container.querySelector("script")).not.toBeInTheDocument();
  expect(container).toHaveTextContent('alert("unsafe")');
});

test("keeps an unclosed streaming fence as one code block until it closes", async () => {
  const initialContent = "Stable paragraph.\n\n```ts\nconst first = 1;\n";
  const { container, rerender } = render(MessageResponse, {
    props: {
      content: initialContent,
      markdown: true,
      streaming: true,
      streamId: "assistant-message-1",
    },
  });

  expect(await screen.findByText("Stable paragraph.")).toBeInTheDocument();
  await waitFor(() =>
    expect(container.querySelector("[data-code-block] code")).toHaveTextContent("const first = 1;"),
  );
  const stableParagraph = screen.getByText("Stable paragraph.");
  expect(container.querySelectorAll("[data-code-block]")).toHaveLength(1);

  const contentWithBlankLine = `${initialContent}\nconst second = 2;\n`;
  await rerender({
    content: contentWithBlankLine,
    markdown: true,
    streaming: true,
    streamId: "assistant-message-1",
  });

  await waitFor(() =>
    expect(container.querySelector("[data-code-block] code")).toHaveTextContent(
      "const second = 2;",
    ),
  );
  expect(screen.getByText("Stable paragraph.")).toBe(stableParagraph);
  expect(container.querySelectorAll("[data-code-block]")).toHaveLength(1);
  const codeLines = container.querySelectorAll("[data-code-block] .line");
  expect(codeLines).toHaveLength(3);
  expect(codeLines[1]).toBeEmptyDOMElement();

  await rerender({
    content: `${contentWithBlankLine}\`\`\`\nAfter the code.`,
    markdown: true,
    streaming: true,
    streamId: "assistant-message-1",
  });

  await waitFor(() => expect(screen.getByText("After the code.")).toBeInTheDocument());
  expect(screen.getByText("Stable paragraph.")).toBe(stableParagraph);
  expect(container.querySelectorAll("[data-code-block]")).toHaveLength(1);
});

test("local Markdown keeps a loopback link as a direct new-tab link", () => {
  const href = "http://localhost:5173/path";
  render(MessageResponse, { props: { markdown: true, content: `[preview](${href})` } });
  const link = screen.getByRole("link");
  expect(link).toHaveAttribute("href", href);
  expect(link).toHaveAttribute("target", "_blank");
  expect(link.dispatchEvent(new MouseEvent("click", { cancelable: true }))).toBe(true);
});

test("message images wait for consent before contacting an external origin", () => {
  render(MessageResponse, {
    props: { markdown: true, content: "![Diagram](https://example.com/diagram.png)" },
  });
  expect(screen.queryByRole("img")).toBeNull();
  expect(screen.getByText("example.com")).toBeInTheDocument();
});

test("renders a four-space indented code block as literal text", () => {
  const { container } = render(MessageResponse, {
    props: { markdown: true, content: "Before\n\n    <sample>\n      second line" },
  });

  expect(container.querySelector("pre code")?.textContent).toBe("<sample>\n  second line");
  expect(container.querySelector("sample")).toBeNull();
});

test.each(["user", "default", "context"] as const)(
  "renders soft breaks according to the %s message variant",
  (variant) => {
    const { container } = render(MessageResponse, {
      props: { variant, markdown: true, content: "**first**\nsecond\n\nthird" },
    });

    const paragraphs = container.querySelectorAll("p");
    expect(paragraphs).toHaveLength(2);
    expect(paragraphs[0].querySelectorAll("strong + br")).toHaveLength(variant === "user" ? 1 : 0);
    expect(paragraphs[1]).toHaveTextContent("third");
  },
);

test("preserves Markdown blocks around user-entered line breaks", () => {
  const { container } = render(MessageResponse, {
    props: {
      variant: "user",
      markdown: true,
      content: [
        "- first",
        "- second",
        "",
        "> quoted",
        "> continuation",
        "",
        "```",
        "one",
        "two",
        "```",
        "",
        "| column |",
        "| --- |",
        "| value |",
      ].join("\n"),
    },
  });

  expect(container.querySelectorAll("ul > li")).toHaveLength(2);
  expect(container.querySelector("blockquote p br")).toBeInTheDocument();
  expect(container.querySelector("pre code")?.textContent).toBe("one\ntwo");
  expect(container.querySelector("tbody td")).toHaveTextContent("value");
  expect(container.querySelectorAll("br")).toHaveLength(1);
});

test("keeps file URLs inert without a session", () => {
  const { container } = render(MessageResponse, {
    markdown: true,
    content: "[file](file:///repo/file.svx)",
  });
  expect(container).toHaveTextContent("file");
  expect(container.querySelector("a[href]")).toBeNull();
});

test("blocks remote file hosts and unsafe schemes but routes local file images to links", () => {
  const { container } = render(MessageResponse, {
    markdown: true,
    sessionId: "session-1",
    linkBase: "/repo/",
    content:
      "[remote](file://evil.com/file.md) [js](javascript:alert(1)) [data](data:text/plain,unsafe) ![image](file:///repo/img.png)",
  });
  expect(container.querySelector("img")).toBeNull();
  expect([...container.querySelectorAll("a[href]")].map((a) => a.getAttribute("href"))).toEqual([
    "/repo/img.png",
  ]);
});

test("GFM formatting admits only inert attributes and rejects active tags", () => {
  const { container } = render(MessageResponse, {
    markdown: true,
    content:
      '<details open onclick="bad()"><summary>Info</summary><kbd style="background:url(https://bad.test)">key</kbd><a href="javascript:bad()">bad</a><picture><source srcset="https://bad.test"></picture><script>bad()</script><iframe></iframe><svg></svg><form></form><object></object><embed><style></style></details>',
  });
  expect(container.querySelector("details[open] summary")).toBeInTheDocument();
  expect(container.querySelector("kbd")).toBeInTheDocument();
  expect(
    container.querySelector(
      "[onclick],[style],a[href],[srcset],script,iframe,svg,form,object,embed,style",
    ),
  ).toBeNull();
});

test("linked badges in messages wait for consent", async () => {
  const { container } = render(MessageResponse, {
    markdown: true,
    content: "[![badge](https://cdn.example.com/x.svg)](https://example.com)",
  });
  expect(container.querySelector("img")).toBeNull();
  await fireEvent.click(screen.getByRole("button"));
  expect(await screen.findByAltText("badge")).toHaveAttribute(
    "src",
    "https://cdn.example.com/x.svg",
  );
});
