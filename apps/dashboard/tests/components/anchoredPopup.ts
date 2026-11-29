import { vi } from "vitest";

export function stubAnchoredPopupLayout() {
  // jsdom has no layout; give the anchored popup a visible viewport and editor.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 100, 600, 80),
  );
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([
    new DOMRect(0, 100, 600, 80),
  ] as unknown as DOMRectList);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
}
