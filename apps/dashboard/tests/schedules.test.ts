import { fireEvent, render, screen, within, waitFor } from "@testing-library/svelte";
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
  await user.click(await screen.findByRole("button", { name: /More actions/ }));
  await user.click(await screen.findByText("Transfer schedule…"));
  const dialog = within(await screen.findByRole("dialog"));
  const bot = dialog.getByRole("combobox", { name: "Bot" });
  const chat = dialog.getByRole("combobox", { name: "Destination chat" });
  expect(bot).toHaveTextContent("Choose a Bot");
  expect(chat).toBeDisabled();
  async function choose(trigger: HTMLElement, name: string, key: "Home" | "End") {
    await fireEvent.keyDown(trigger, { key: "ArrowDown" });
    await screen.findByRole("option", { name });
    await fireEvent.keyDown(trigger, { key });
    await fireEvent.keyDown(trigger, { key: "Enter" });
  }
  await choose(bot, "Ops", "Home");
  await choose(chat, "Other", "End");
  await choose(chat, "Main chat", "Home");
  expect(chat).toHaveTextContent("Main chat");
  await choose(chat, "Other", "End");
  expect(chat).toHaveTextContent("Other");
  await choose(bot, "Review", "End");
  expect(chat).toHaveTextContent("Main chat");
  await user.click(dialog.getByRole("button", { name: "Transfer schedule" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(destination).toEqual({ bot_id: "review", topic_id: null });
  expect(screen.getByRole("article")).toHaveTextContent("review");
});

async function openEditor(workflow = false) {
  const task = {
    schedule_id: "daily",
    kind: workflow ? "workflow" : "session",
    profile_id: workflow ? null : "writer",
    profile_name: workflow ? null : "Writer",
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
              execution_profile_id: "editor",
              execution_profile_name: "Editor",
              depends_on: ["start"],
            },
            {
              id: "start",
              title: "Draft",
              phase: "Write",
              instructions: "Write",
              execution_profile_id: "writer",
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
    if (url.endsWith("/schedules/profiles"))
      return Response.json({
        data: [
          {
            profile_id: "writer",
            name: "Writer",
            client_type: "pi",
            client_key: "default",
            model: null,
          },
          {
            profile_id: "editor",
            name: "Editor",
            client_type: "acp",
            client_key: "kiro",
            model: "test",
          },
        ],
      });
    if (url.endsWith("/schedules/daily") && init?.method === "PATCH") {
      const body = JSON.parse(String(init.body));
      patch(body);
      if (body.prompt) task.prompt = body.prompt;
      if (body.profile_id) {
        task.profile_id = body.profile_id;
        task.profile_name = "Editor";
      }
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
  const buttons = await screen.findAllByRole("button", { name: "Edit" });
  expect(screen.queryByRole("button", { name: "All" })).not.toBeInTheDocument();
  if (workflow) expect(buttons[0].closest("section")).toHaveTextContent("Draft");
  await user.click(buttons.at(-1)!);
  const detail = within(screen.getByRole("article"));
  return {
    user,
    patch,
    field: detail.getByRole("textbox"),
    save: detail.getByRole("button", { name: "Save" }),
  };
}

async function chooseProfile(key: "Home" | "End") {
  const trigger = screen.getByRole("combobox", { name: "Agent Profile" });
  await waitFor(() => expect(trigger).toBeEnabled());
  await fireEvent.keyDown(trigger, { key: "ArrowDown" });
  await screen.findAllByRole("option");
  await fireEvent.keyDown(trigger, { key });
  await fireEvent.keyDown(trigger, { key: "Enter" });
  await waitFor(() => expect(document.body.style.pointerEvents).not.toBe("none"));
  return trigger;
}

test("a session profile switch can be reverted or saved without sending the prompt", async () => {
  const { user, patch, save } = await openEditor();
  const trigger = await chooseProfile("End");
  expect(trigger).toHaveTextContent("acp/kiro · test");
  expect(save).toBeEnabled();
  expect(screen.getByText("This session has unsaved changes.")).toBeInTheDocument();
  await chooseProfile("Home");
  expect(trigger).toHaveTextContent("pi · Default model");
  expect(save).toBeDisabled();
  await chooseProfile("End");
  await user.click(save);
  expect(patch).toHaveBeenCalledExactlyOnceWith({ profile_id: "editor" });
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  expect(screen.getByRole("article")).toHaveTextContent("Editor");
});

test("workflow profile and instruction edits target the same node by ID", async () => {
  const { user, patch, field, save } = await openEditor(true);
  await chooseProfile("Home");
  expect(screen.getByText("Node 2 has unsaved changes.")).toBeInTheDocument();
  await user.type(field, " again");
  await user.click(save);
  expect(patch).toHaveBeenCalledExactlyOnceWith({
    nodes: [{ id: "end", instructions: "Read again", execution_profile_id: "writer" }],
  });
});

test("editing a session preserves Markdown and refreshes the title", async () => {
  const { user, patch, field: prompt, save } = await openEditor();
  expect(prompt).toHaveValue("Original");
  expect(save).toBeDisabled();
  await user.clear(prompt);
  await user.type(prompt, "   ");
  expect(save).toBeDisabled();
  await user.type(prompt, "New title.\n**Report**");
  await user.click(save);
  expect(patch).toHaveBeenCalledWith({ prompt: "   New title.\n**Report**" });
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  expect(screen.getByText("New title")).toBeInTheDocument();
});

test("workflow prompts follow dependencies and only changed nodes are submitted", async () => {
  const { user, patch, field: review, save } = await openEditor(true);
  expect(screen.getAllByRole("textbox")).toHaveLength(1);
  expect(review).toHaveValue("Read");
  await user.clear(review);
  await user.type(review, " \n");
  expect(save).toBeDisabled();
  await user.clear(review);
  await user.type(review, "Check");
  await user.click(save);
  expect(patch).toHaveBeenCalledExactlyOnceWith({ nodes: [{ id: "end", instructions: "Check" }] });
});

test("a workflow draft is marked in the contents and Escape cancels only that node", async () => {
  const { user, field, patch } = await openEditor(true);
  await user.type(field, " more");
  expect(screen.getByText("Node 2 has unsaved changes.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Edit" })).toBeDisabled();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.getByText("Read")).toBeInTheDocument();
  expect(screen.queryByText("Node 2 has unsaved changes.")).toBeNull();
  expect(patch).not.toHaveBeenCalled();
});

test("desktop history shows five runs, failure and skip details, and loads older runs", async () => {
  const runs = Array.from({ length: 7 }, (_, i) => ({
    run_id: String(i),
    created_at: "2026-12-13T01:30:00Z",
    device_timezone: "UTC",
    status: i === 0 ? "failed" : i === 1 ? "skipped" : "completed",
    workflow_id: i === 0 ? "failed-workflow" : null,
    skip_reason: i === 1 ? "overlap_active" : null,
    duration_ms: i === 1 ? null : 4000,
  }));
  vi.spyOn(page, "url", "get").mockReturnValue(
    new URL("http://localhost/dashboard/schedules?id=history"),
  );
  vi.stubGlobal("fetch", async (url: string) => {
    if (url.endsWith("/schedules"))
      return Response.json({
        data: [
          {
            schedule_id: "history",
            enabled: true,
            kind: "workflow",
            workflow: { title: "Report", nodes: [] },
            target_state: "idle",
            delivery_target_kind: "session",
            cron_expr: "0 9 * * *",
            device_timezone: "UTC",
          },
        ],
      });
    if (url.endsWith("/history/run")) {
      runs.unshift({ ...runs[2], run_id: "manual" });
      return Response.json({ data: runs[0] });
    }
    if (url.includes("/runs?"))
      return Response.json({
        data: runs.slice(0, Number(new URL(url, "http://localhost").searchParams.get("limit"))),
      });
    if (url.endsWith("/workflows/failed-workflow/context"))
      return Response.json({
        data: {
          context: {
            workflow: {
              state: "failed",
              nodes: [{ id: "review", title: "Check draft", status: "failed" }],
            },
          },
        },
      });
    throw new Error("Unexpected request " + url);
  });
  render(SchedulesPage);
  expect(await screen.findByText("review")).toBeInTheDocument();
  expect(screen.getByText("Previous run still active")).toBeInTheDocument();
  expect(screen.getAllByRole("row")).toHaveLength(6);
  await userEvent.setup().click(screen.getByRole("button", { name: "Load earlier runs" }));
  await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(8));
  expect(screen.queryByText("Load earlier runs")).toBeNull();
  await userEvent.setup().click(screen.getByRole("button", { name: "Run now" }));
  expect(await screen.findByText("Manual")).toBeInTheDocument();
});
