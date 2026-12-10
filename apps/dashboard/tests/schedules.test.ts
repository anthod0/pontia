import { render, screen, within, waitFor } from "@testing-library/svelte";
import { page } from "$app/state";
import userEvent from "@testing-library/user-event";
import SchedulesPage from "../src/pages/SchedulesPage.svelte";
import { afterEach, expect, test, vi } from "vitest";
import { testDevice } from "./deviceFixture";
import { scheduleTitle, cadence, slot } from "../src/features/schedules/format";
import { translate } from "$lib/i18n";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test("accepts the Dashboard delete response with a null payload", async () => {
  const fetch = vi.fn(async () => Response.json({ data: null, error: null }));
  vi.stubGlobal("fetch", fetch);
  await expect(testDevice.api.deleteSchedule("sch_test")).resolves.toBeUndefined();
  expect(fetch).toHaveBeenCalledWith(
    "/api/v1/schedules/sch_test",
    expect.objectContaining({ method: "DELETE" }),
  );
});

test("formats complex schedule details", () => {
  const expression = "15 9,14 * * 1-5";
  expect(cadence(expression, "en", translate)).toBe(expression);
  expect(scheduleTitle({ workflow: null, prompt: "Inspect pontia.dev. Report any outages." })).toBe(
    "Inspect pontia.dev",
  );
  expect(slot("2026-01-01T16:35:00Z", "Asia/Shanghai", "en")).toMatch(/Jan 2.*00:35/);
});

test("switching Bots clears the previous Topic and refreshes the transferred schedule", async () => {
  let destination = { bot_id: "ops", topic_id: "daily" as string | null };
  const fetch = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith("/schedules/daily/transfer") && init?.method === "POST") {
      destination = JSON.parse(String(init.body));
      return Response.json({ data: "daily" });
    }
    if (url.endsWith("/schedules")) {
      return Response.json({
        data: [
          {
            schedule_id: "daily",
            kind: "session",
            workflow: null,
            prompt: "Daily report",
            enabled: true,
            cron_expr: "0 9 * * *",
            device_timezone: "UTC",
            delivery_target_kind: "bot",
            delivery_target_id: destination.bot_id,
            delivery_topic_id: destination.topic_id,
            topic_title: destination.topic_id,
            topic_status: destination.topic_id ? "open" : null,
            target_name: destination.bot_id,
            target_state: { kind: "idle" },
            next_run_at: null,
          },
        ],
      });
    }
    if (url.includes("/runs?")) return Response.json({ data: [] });
    if (url.endsWith("/bots"))
      return Response.json({
        data: {
          bots: [
            { bot_id: "ops", name: "Ops" },
            { bot_id: "review", name: "Review" },
          ],
        },
      });
    if (url.endsWith("/topics?filter=open"))
      return Response.json({
        data: { topics: [{ id: "other", title: "Other" }], next_before: null },
      });
    throw new Error("Unexpected request " + url);
  });
  vi.stubGlobal("fetch", fetch);
  vi.spyOn(page, "url", "get").mockReturnValue(
    new URL("http://localhost/dashboard/schedules?id=daily"),
  );
  render(SchedulesPage);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Transfer schedule…" }));
  const dialog = within(await screen.findByRole("dialog"));
  const bot = dialog.getByRole("combobox", { name: "Bot" });
  await dialog.findByRole("option", { name: "Ops" });
  await user.selectOptions(bot, "ops");
  await dialog.findByRole("option", { name: "Other" });
  const chat = dialog.getByRole("combobox", { name: "Destination chat" });
  await user.selectOptions(chat, "other");
  await user.selectOptions(bot, "review");
  expect(chat).toHaveValue("");
  await user.click(dialog.getByRole("button", { name: "Transfer schedule" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(destination).toEqual({ bot_id: "review", topic_id: null });
  expect(screen.getByRole("article")).toHaveTextContent("review");
});
