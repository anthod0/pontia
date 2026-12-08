import { flushSync } from "svelte";
import { afterEach, expect, test } from "vitest";
import { TopicColumn, fitsTopicColumn } from "../src/features/bots/topicColumn.svelte";

afterEach(() => localStorage.removeItem("pontia.topicColumnDetached"));

test.each([
  [735, false, false],
  [736, false, true],
  [1055, true, false],
  [1056, true, true],
] as const)(
  "available width %i with docked panel %s permits detaching: %s",
  (width, docked, fits) => {
    expect(fitsTopicColumn(width, docked)).toBe(fits);
  },
);

test("detachment survives a narrow viewport, leaving Bot pages, and reopening the dashboard", () => {
  let available = 1100;
  let botPage = true;
  const reopen = () =>
    new TopicColumn(
      () => fitsTopicColumn(available, true),
      () => botPage,
    );
  const column = reopen();
  expect(column.visible).toBe(false);
  column.setDetached(true);
  available = 900;
  expect(column.visible).toBe(false);
  const restored = reopen();
  available = 1100;
  expect(restored.visible).toBe(true);
  botPage = false;
  expect(restored.visible).toBe(false);
  botPage = true;
  expect(restored.visible).toBe(true);
  restored.setDetached(false);
  expect(reopen().visible).toBe(false);
});

test("only explicit pin and unpin actions request motion when visibility changes", () => {
  localStorage.setItem("pontia.topicColumnDetached", "true");
  let fits = $state(false);
  let botPage = $state(true);
  const column = new TopicColumn(
    () => fits,
    () => botPage,
  );
  const changes: { visible: boolean; animate: boolean }[] = [];
  const stop = $effect.root(() => {
    $effect(() => {
      changes.push({ visible: column.visible, animate: column.toggling });
    });
  });
  try {
    flushSync();
    flushSync(() => {
      fits = true;
    });
    flushSync(() => {
      botPage = false;
    });
    flushSync(() => {
      botPage = true;
    });
    column.setDetached(false);
    column.setDetached(true);
    expect(changes).toEqual([
      { visible: false, animate: false },
      { visible: true, animate: false },
      { visible: false, animate: false },
      { visible: true, animate: false },
      { visible: false, animate: true },
      { visible: true, animate: true },
    ]);
  } finally {
    stop();
  }
});
