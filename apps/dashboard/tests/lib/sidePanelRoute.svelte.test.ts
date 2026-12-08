import "../shallowRouting";
import { page } from "$app/state";
import { flushSync } from "svelte";
import { expect, test } from "vitest";
import { SidePanelRoute, panelToggleRequested } from "../../src/lib/sidePanelRoute.svelte";

test("a deep link and route restoration open directly while explicit toggles request motion", async () => {
  history.replaceState({}, "", "/dashboard/chat/a?panel=files");
  const route = new SidePanelRoute(["files"], "files", () => ({}));
  const changes: { open: boolean; animate: boolean }[] = [];
  const stop = $effect.root(() => {
    $effect(() => {
      changes.push({
        open: route.open,
        animate: panelToggleRequested(page.url.pathname, route.open),
      });
    });
  });
  try {
    flushSync();
    await route.close();
    await route.show();
    history.pushState({}, "", "/dashboard/chat/b?panel=files");
    dispatchEvent(new PopStateEvent("popstate"));
    flushSync();
    expect(changes).toEqual([
      { open: true, animate: false },
      { open: false, animate: true },
      { open: true, animate: true },
      { open: true, animate: false },
    ]);
  } finally {
    stop();
  }
});
