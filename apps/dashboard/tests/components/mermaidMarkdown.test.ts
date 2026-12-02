import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import MessageResponse from "../../src/lib/components/ai-elements/message/message-response.svelte";
import { renderMermaid } from "../../src/lib/components/ai-elements/message/mermaidDiagram";

const panzoom = vi.hoisted(() => ({
  destroy: vi.fn(),
  reset: vi.fn(),
  zoomIn: vi.fn(),
  zoomOut: vi.fn(),
  zoomWithWheel: vi.fn(),
}));

vi.mock("@panzoom/panzoom", () => ({ default: vi.fn(() => panzoom) }));

vi.mock("../../src/lib/components/ai-elements/message/mermaidDiagram", () => ({
  renderMermaid: vi.fn(),
}));

test("a streaming Mermaid fence shows source until its matching delimiter arrives", async () => {
  vi.mocked(renderMermaid).mockResolvedValue({
    svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 128"><rect width="256" height="128" /></svg>',
  });
  const source = "flowchart LR\n  A --> B";
  const props = { markdown: true, streaming: true, streamId: "reply" };
  const open = "~~~~mermaid\n" + source;
  const { container, rerender } = render(MessageResponse, { props: { ...props, content: open } });
  expect(container.querySelector("code")).toHaveTextContent("A --> B");
  expect(renderMermaid).not.toHaveBeenCalled();

  await rerender({ ...props, content: open + "\n~~~~" });
  expect(await screen.findByRole("img", { name: "Mermaid diagram" })).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Source" }));
  expect(container.querySelector("code")?.textContent).toBe(source);
  await fireEvent.click(screen.getByRole("button", { name: "Diagram" }));
  expect(screen.getByRole("img", { name: "Mermaid diagram" })).toBeVisible();
});

test("a rejected diagram leaves its own source visible alongside a valid diagram", async () => {
  vi.mocked(renderMermaid).mockImplementation(async (text) => {
    if (text.includes("invalid")) throw new Error("Parse error");
    return {
      svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="200" height="100" /></svg>',
    };
  });
  const { container } = render(MessageResponse, {
    props: {
      markdown: true,
      content: "```mermaid\ninvalid\n```\n\n```mermaid\nflowchart LR\nA-->B\n```",
    },
  });
  expect(await screen.findByRole("img", { name: "Mermaid diagram" })).toBeVisible();
  expect(container.querySelector("code")?.textContent).toBe("invalid");
});

test("Mermaid preview controls zoom, reset, download, and open fullscreen", async () => {
  vi.mocked(renderMermaid).mockResolvedValue({
    svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><rect width="320" height="180" /></svg>',
  });
  const createObjectURL = vi.fn(() => "blob:mermaid");
  const revokeObjectURL = vi.fn();
  vi.stubGlobal("URL", { ...URL, createObjectURL, revokeObjectURL });
  const downloadClick = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  const requestFullscreen = vi.fn().mockRejectedValue(new DOMException("not granted"));
  Object.defineProperty(HTMLElement.prototype, "requestFullscreen", {
    configurable: true,
    value: requestFullscreen,
  });

  const { container } = render(MessageResponse, {
    props: { markdown: true, content: "```mermaid\nflowchart LR\nA-->B\n```" },
  });
  await screen.findByRole("img", { name: "Mermaid diagram" });

  await fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
  await fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
  await fireEvent.click(screen.getByRole("button", { name: "Reset view" }));
  expect(panzoom.zoomIn).toHaveBeenCalledOnce();
  expect(panzoom.zoomOut).toHaveBeenCalledOnce();
  expect(panzoom.reset).toHaveBeenCalledOnce();

  const viewport = container.querySelector<HTMLElement>(".mermaid-viewport")!;
  await fireEvent.wheel(viewport, { deltaY: 100 });
  expect(panzoom.zoomWithWheel).not.toHaveBeenCalled();
  await fireEvent.wheel(viewport, { ctrlKey: true, deltaY: 100 });
  expect(panzoom.zoomWithWheel).toHaveBeenCalledOnce();

  await fireEvent.click(screen.getByRole("button", { name: "Download SVG" }));
  expect(createObjectURL).toHaveBeenCalledWith(expect.objectContaining({ type: "image/svg+xml" }));
  expect(downloadClick).toHaveBeenCalledOnce();
  expect(revokeObjectURL).toHaveBeenCalledWith("blob:mermaid");

  await fireEvent.click(screen.getByRole("button", { name: "Open fullscreen" }));
  expect(requestFullscreen).toHaveBeenCalledOnce();
  expect(screen.getByRole("button", { name: "Exit fullscreen" })).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Exit fullscreen" }));
  expect(screen.getByRole("button", { name: "Open fullscreen" })).toBeVisible();
});
