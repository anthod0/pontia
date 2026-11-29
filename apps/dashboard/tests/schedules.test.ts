import { afterEach, expect, test, vi } from "vitest";
import { testDevice } from "./deviceFixture";
import { scheduleTitle, updateCommand, cadence, slot } from "../src/features/schedules/format";
import { translate } from "$lib/i18n";

afterEach(() => vi.unstubAllGlobals());

test("accepts the Dashboard delete response with a null payload", async () => {
  const fetch = vi.fn(async () => Response.json({ data: null, error: null }));
  vi.stubGlobal("fetch", fetch);
  await expect(testDevice.api.deleteSchedule("sch_test")).resolves.toBeUndefined();
  expect(fetch).toHaveBeenCalledWith(
    "/api/v1/schedules/sch_test",
    expect.objectContaining({ method: "DELETE" }),
  );
});

test("keeps complex cron syntax and generates a runnable edit command", () => {
  const expression = "15 9,14 * * 1-5";
  expect(cadence(expression, "en", translate)).toBe(expression);
  expect(updateCommand("sch_123", expression)).toBe(
    "pontia schedule update sch_123 --cron '15 9,14 * * 1-5'",
  );
  expect(scheduleTitle("Inspect pontia.dev. Report any outages.")).toBe("Inspect pontia.dev");
  expect(slot("2026-01-01T16:35:00Z", "Asia/Shanghai", "en")).toMatch(/Jan 2.*00:35/);
});
