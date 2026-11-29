import { beforeEach, describe, expect, it } from "vitest";
import { StarPromptState } from "$lib/githubStar.svelte";
import { writeStored } from "$lib/storage";

beforeEach(() => writeStored("pontia.githubStar", null));

async function qualify() {
  const tab = new StarPromptState();
  for (let n = 0; n < 8; n++) await tab.recordSend("day1");
  await tab.recordSend("day2");
  await tab.recordSend("day3");
  return tab;
}

describe("GitHub star prompt", () => {
  it("requires both thresholds and a fresh page load", async () => {
    const tab = new StarPromptState();
    for (let n = 0; n < 10; n++) await tab.recordSend("day1");
    await tab.recordSend("day2");
    expect(new StarPromptState().available("day2")).toBe(false);
    await tab.recordSend("day3");
    expect(tab.available("day3")).toBe(false);
    expect(new StarPromptState().available("day3")).toBe(true);
  });

  it("does not qualify with nine sends across three dates", async () => {
    const tab = new StarPromptState();
    for (let n = 0; n < 9; n++) await tab.recordSend(String(n % 3));
    expect(new StarPromptState().eligibleOnLoad).toBe(false);
  });

  it("skips a competing notice day and allows three distinct days of exposure", async () => {
    await qualify();
    const tab = new StarPromptState();
    await tab.skipToday("day4");
    expect(new StarPromptState().available("day4")).toBe(false);
    for (const day of ["day5", "day5", "day7", "day9"]) {
      expect(tab.available(day)).toBe(true);
      await tab.shown(day);
    }
    expect(tab.available("day9")).toBe(true);
    await tab.checkDay("day10");
    expect(new StarPromptState().eligibleOnLoad).toBe(false);
  });

  it.each(["clicked", "dismissed"] as const)("synchronizes %s across open tabs", async (action) => {
    await qualify();
    const first = new StarPromptState();
    const second = new StarPromptState();
    await first.finish(action);
    second.sync(new StorageEvent("storage", { key: "pontia.githubStar" }));
    expect(second.available("day3")).toBe(false);
    await second.shown("day3");
    expect(new StarPromptState().eligibleOnLoad).toBe(false);
  });

  it("retires when the permanent link is used before qualification", async () => {
    await new StarPromptState().finish("clicked");
    await qualify();
    expect(new StarPromptState().eligibleOnLoad).toBe(false);
  });
});

it("preserves a skipped date when qualification comes later that day", async () => {
  await new StarPromptState().skipToday("day3");
  await qualify();
  const tab = new StarPromptState();
  expect(tab.available("day3")).toBe(false);
  expect(tab.available("day4")).toBe(true);
});

it("resumes counting after an invalid stored state", async () => {
  writeStored(
    "pontia.githubStar",
    JSON.stringify({ state: "unknown", sends: 2, days: [], shownDays: [] }),
  );
  await qualify();
  expect(new StarPromptState().eligibleOnLoad).toBe(true);
});
