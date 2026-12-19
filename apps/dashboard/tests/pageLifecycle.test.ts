import { expect, test, vi } from "vitest";
import { pageLifecycle } from "../src/services/pageLifecycle";

test("wakes only once on visible restoration and always reports online separately", () => {
  const events: string[] = [];
  const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  const stop = pageLifecycle.subscribe((event) => events.push(event));
  try {
    window.dispatchEvent(new Event("focus"));
    window.dispatchEvent(new Event("pageshow"));
    visibility.mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    document.dispatchEvent(new Event("freeze"));
    window.dispatchEvent(new Event("pagehide"));
    document.dispatchEvent(new Event("resume"));
    expect(events).toEqual(["suspend"]);
    visibility.mockReturnValue("visible");
    window.dispatchEvent(new Event("pageshow"));
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("online"));
    expect(events).toEqual(["suspend", "wake", "networkOnline"]);
  } finally {
    stop();
    visibility.mockRestore();
  }
});
