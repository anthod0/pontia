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

async function openEditor(workflow = false) {
  const task = {
    schedule_id: "daily",
    kind: workflow ? "workflow" : "session",
    prompt: workflow ? null : "Original",
    workflow: workflow
      ? {
          title: "Daily report",
          nodes: [
            {
              id: "end",
              title: "Review",
              phase: "Publish",
              instructions: "Read",
              execution_profile_name: "Editor",
              depends_on: ["start"],
            },
            {
              id: "start",
              title: "Draft",
              phase: "Write",
              instructions: "Write",
              execution_profile_name: "Writer",
              depends_on: [],
            },
          ],
        }
      : null,
    enabled: true,
    cron_expr: "0 9 * * *",
    device_timezone: "UTC",
    delivery_target_kind: "session",
    delivery_target_id: "parent",
    target_state: "idle",
  };
  const patch = vi.fn();
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (url.endsWith("/schedules/daily") && init?.method === "PATCH") {
      const body = JSON.parse(String(init.body));
      patch(body);
      if (body.prompt) task.prompt = body.prompt;
      return Response.json({ data: "daily" });
    }
    if (url.endsWith("/schedules")) return Response.json({ data: [task] });
    if (url.includes("/runs?")) return Response.json({ data: [] });
    throw new Error("Unexpected request " + url);
  });
  vi.spyOn(page, "url", "get").mockReturnValue(
    new URL("http://localhost/dashboard/schedules?id=daily"),
  );
  render(SchedulesPage);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Edit" }));
  const dialog = within(await screen.findByRole("dialog"));
  return {
    user,
    patch,
    fields: dialog.getAllByRole("textbox"),
    save: dialog.getByRole("button", { name: "Save" }),
  };
}

test("editing a session preserves Markdown and refreshes the title", async () => {
  const {
    user,
    patch,
    fields: [prompt],
    save,
  } = await openEditor();
  expect(prompt).toHaveValue("Original");
  expect(save).toBeDisabled();
  await user.clear(prompt);
  await user.type(prompt, "   ");
  expect(save).toBeDisabled();
  await user.type(prompt, "New title.\n**Report**");
  await user.click(save);
  expect(patch).toHaveBeenCalledWith({ prompt: "   New title.\n**Report**" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.getByText("New title")).toBeInTheDocument();
});

test("workflow prompts follow dependencies and only changed nodes are submitted", async () => {
  const {
    user,
    patch,
    fields: [draft, review],
    save,
  } = await openEditor(true);
  expect(draft).toHaveValue("Write");
  expect(review).toHaveValue("Read");
  await user.clear(review);
  await user.type(review, " \n");
  expect(save).toBeDisabled();
  await user.clear(review);
  await user.type(review, "Check");
  await user.click(save);
  expect(patch).toHaveBeenCalledExactlyOnceWith({ nodes: [{ id: "end", instructions: "Check" }] });
});
