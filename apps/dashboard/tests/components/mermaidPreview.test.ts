import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import MermaidPreview from "../../src/lib/components/ai-elements/message/MermaidPreview.svelte";

// Use the browser ESM entry that Vite selects for the Dashboard.
vi.mock("@panzoom/panzoom", () => vi.importActual("@panzoom/panzoom/dist/panzoom.es.js"));

test("dragging from empty viewport space pans the zoomed diagram", async () => {
  const { container } = render(MermaidPreview, {
    props: { svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" />' },
  });
  const viewport = container.querySelector<HTMLElement>(".mermaid-viewport")!;
  let movement: { x: number; y: number } | undefined;
  viewport.addEventListener(
    "panzoompan",
    (event) => {
      const { x, y, scale, originalEvent } = (event as CustomEvent).detail;
      if (originalEvent?.type === "pointermove") movement = { x: x * scale, y: y * scale };
    },
    true,
  );

  await fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
  await fireEvent.pointerDown(viewport, { pointerId: 1, clientX: 10, clientY: 10 });
  await fireEvent.pointerMove(viewport, { pointerId: 1, clientX: 70, clientY: 90 });
  await fireEvent.pointerUp(viewport, { pointerId: 1 });

  await waitFor(() => {
    expect(movement?.x).toBeCloseTo(60);
    expect(movement?.y).toBeCloseTo(80);
  });
});
