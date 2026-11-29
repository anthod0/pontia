import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import MessageResponse from "../../src/lib/components/ai-elements/message/message-response.svelte";
import { renderMermaid } from "../../src/lib/components/ai-elements/message/mermaidDiagram";

vi.mock("../../src/lib/components/ai-elements/message/mermaidDiagram", () => ({
  renderMermaid: vi.fn(),
}));

test("a streaming Mermaid fence shows source until its matching delimiter arrives", async () => {
  vi.mocked(renderMermaid).mockResolvedValue({ src: "diagram.svg", width: 256 });
  const source = "flowchart LR\n  A --> B";
  const props = { markdown: true, streaming: true, streamId: "reply" };
  const open = "~~~~mermaid\n" + source;
  const { container, rerender } = render(MessageResponse, { props: { ...props, content: open } });
  expect(container.querySelector("code")).toHaveTextContent("A --> B");
  expect(renderMermaid).not.toHaveBeenCalled();

  await rerender({ ...props, content: open + "\n~~~~" });
  expect(await screen.findByRole("img", { name: "Mermaid diagram" })).toHaveAttribute(
    "src",
    "diagram.svg",
  );
  await fireEvent.click(screen.getByRole("button", { name: "Source" }));
  expect(container.querySelector("code")?.textContent).toBe(source);
  await fireEvent.click(screen.getByRole("button", { name: "Diagram" }));
  expect(screen.getByRole("img", { name: "Mermaid diagram" })).toBeVisible();
});

test("a rejected diagram leaves its own source visible alongside a valid diagram", async () => {
  vi.mocked(renderMermaid).mockImplementation(async (text) => {
    if (text.includes("invalid")) throw new Error("Parse error");
    return { src: "valid.svg", width: 200 };
  });
  const { container } = render(MessageResponse, {
    props: {
      markdown: true,
      content: "```mermaid\ninvalid\n```\n\n```mermaid\nflowchart LR\nA-->B\n```",
    },
  });
  expect(await screen.findByRole("img", { name: "Mermaid diagram" })).toHaveAttribute(
    "src",
    "valid.svg",
  );
  expect(container.querySelector("code")?.textContent).toBe("invalid");
});
