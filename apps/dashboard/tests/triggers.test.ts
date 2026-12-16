import { render, screen, fireEvent } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import type { Trigger, Snapshot } from "../src/api/triggers";
import {
  changedFields,
  chatPath,
  initialInput,
  matches,
  stateOf,
} from "../src/features/triggers/model";
import TriggerForm from "../src/features/triggers/TriggerForm.svelte";
import type { Bot, BotTopicSummary } from "../src/api/types";
import Target from "../src/features/triggers/Target.svelte";
import TriggersPage from "../src/pages/TriggersPage.svelte";
import { testDevice } from "./deviceFixture";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
const sample: Snapshot = {
  hostname: "dev",
  cpu_percent: 90,
  memory_percent: 78,
  cpu_cores: 4,
  load_avg: [1, 1, 1],
  memory_used_bytes: 0,
  memory_total_bytes: 1,
  disk: null,
  disks: [],
  sampled_at: "",
};
const row: Trigger = {
  ...initialInput(),
  name: "Watch load",
  trigger_id: "t1",
  enabled: true,
  disabled_reason: null,
  delivery_target_id: "ops",
  target_name: "Operations",
  target_state: { kind: "idle" },
  topic_title: null,
  topic_status: null,
  phase: "ok",
  breach_since: null,
  alerted_at: null,
  cooldown_until: null,
  last_checked_at: null,
  last_triggered_at: null,
  last_sample: null,
  last_error: null,
  consecutive_errors: 0,
  last_event: null,
};
test("uses inclusive thresholds, combines readings and presets disk monitoring", () => {
  const config = { ...row.source_config, memory_percent: 85 };
  expect(matches(config, sample)).toBe(true);
  expect(matches({ ...config, match_mode: "all" }, sample)).toBe(false);
  const disk = initialInput(undefined, "disk");
  expect(disk.source_config).toMatchObject({
    cpu_percent: null,
    disk_percent: 90,
    disk_path: "/",
    sustain_sec: 600,
  });
  expect(disk.cooldown_sec).toBe(21600);
});
test("prioritizes invalidation, errors and breaches over cooldown", () => {
  const cooling = { ...row, cooldown_until: new Date(1000).toISOString() };
  expect(stateOf(cooling, 1000)).toBe("ok");
  expect(stateOf(cooling, 0)).toBe("cooling");
  expect(stateOf({ ...cooling, phase: "alerting" }, 0)).toBe("alerting");
  const failed = { ...cooling, phase: "pending" as const, last_error: "unavailable" };
  expect(stateOf(failed, 0)).toBe("error");
  expect(stateOf({ ...failed, enabled: false, disabled_reason: "manual" }, 0)).toBe("disabled");
  expect(stateOf({ ...failed, enabled: false, disabled_reason: "topic_archived" }, 0)).toBe(
    "broken",
  );
});
test("does not reset monitoring when editing name and clears topic on a target change", () => {
  const original = initialInput({ ...row, delivery_topic_id: "incident" });
  expect(changedFields(original, { ...original, name: "New" })).toEqual({ name: "New" });
  const bot = {
    delivery_target_kind: "bot" as const,
    delivery_target_id: "alerts",
    delivery_topic_id: null,
  };
  expect(changedFields(original, { ...original, ...bot })).toEqual(bot);
  expect(chatPath(original)).toBe("/bots/ops?topic=incident");
});
test("requires a Bot selection for new triggers and existing session triggers", () => {
  const session = {
    delivery_target_kind: "session" as const,
    delivery_target_id: "active",
    delivery_topic_id: null,
  };
  for (const draft of [initialInput(), initialInput({ ...row, ...session })]) {
    expect(draft).toMatchObject({
      delivery_target_kind: "bot",
      delivery_target_id: "",
      delivery_topic_id: null,
    });
  }
  expect(chatPath(session)).toBe("/chat/active");
});
function bot(bot_id: string): Bot {
  return {
    bot_id,
    name: bot_id,
    avatar_shape: "classic",
    avatar_color: "blue",
    description: null,
    client_type: "pi",
    client_key: "default",
    model: "test",
    reasoning_effort: null,
  };
}

function pinnedTopic(): BotTopicSummary {
  return {
    id: "release",
    title: "Release notes",
    bot_id: "ops",
    color: "blue",
    status: "open",
    work_status: { kind: "idle" },
    pinned: true,
    archived_at: null,
    created_at: "2026-12-08",
    last_activity_at: "2026-12-08",
    message_count: 0,
    reply_count: 0,
    open_todo_count: 2,
    root_message_id: null,
    summary: null,
    summary_updated_at: null,
    root_summary: null,
    latest_reply: null,
  };
}

function mockTargets(count = 2) {
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue(
    ["ops", "writer", ...Array.from({ length: count - 2 }, (_, i) => "bot" + i)].map(bot),
  );
  vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (id) => ({
    topics: id === "ops" ? [pinnedTopic()] : [],
    next_before: null,
  }));
}
async function openPicker() {
  await fireEvent.click(screen.getByRole("button", { name: /Deliver to/ }));
  return screen.findByRole("option", { name: /ops.*1/i });
}
test("navigates active topics and selects one by keyboard", async () => {
  mockTargets();
  const target = initialInput();
  render(Target, { props: { target } });
  await openPicker();
  const list = screen.getByRole("listbox");
  for (const key of ["ArrowRight", "ArrowDown", "Enter"]) await fireEvent.keyDown(list, { key });
  expect(target).toMatchObject({ delivery_target_id: "ops", delivery_topic_id: "release" });
});
test("keeps keyboard navigation in the topic list after loading the last page", async () => {
  mockTargets();
  vi.mocked(testDevice.api.listBotTopics).mockImplementation(async (id, _, before) => ({
    topics:
      id !== "ops"
        ? []
        : before
          ? [{ ...pinnedTopic(), id: "later", title: "Later" }]
          : [pinnedTopic()],
    next_before: id === "ops" && !before ? "next" : null,
  }));
  const target = initialInput();
  render(Target, { props: { target } });
  await openPicker();
  const list = screen.getByRole("listbox");
  for (const key of ["ArrowRight", "ArrowUp", "Enter"]) await fireEvent.keyDown(list, { key });
  await screen.findByRole("option", { name: /Later/ });
  await fireEvent.keyDown(list, { key: "Enter" });
  expect(target).toMatchObject({ delivery_target_id: "ops", delivery_topic_id: "later" });
});
test("finds a topic across Bots without opening a submenu", async () => {
  mockTargets(9);
  const target = initialInput();
  render(Target, { props: { target } });
  await openPicker();
  const input = screen.getByRole("combobox");
  await fireEvent.input(input, { target: { value: "notes" } });
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(target).toMatchObject({ delivery_target_id: "ops", delivery_topic_id: "release" });
});
test.each([
  { ...row, delivery_target_kind: "session" as const },
  {
    ...row,
    delivery_topic_id: "old",
    disabled_reason: "topic_archived" as const,
    topic_title: "Archived",
  },
])(
  "requires a replacement for $delivery_target_kind / $disabled_reason before saving",
  async (original) => {
    mockTargets();
    vi.spyOn(testDevice.api, "loadSnapshot").mockResolvedValue(sample);
    render(TriggerForm, { props: { row: original } });
    const save = screen.getByRole("button", { name: "Save" });
    await openPicker();
    expect(save).toBeDisabled();
    await fireEvent.click(screen.getByRole("option", { name: "writer" }));
    expect(save).toBeEnabled();
  },
);
test("separates preview and delivery and uses the server event cursor", async () => {
  const fetch = vi.fn(async (_url: string, init?: RequestInit) =>
    Response.json({ data: init?.method === "POST" ? {} : [], meta: { next_before: "next" } }),
  );
  vi.stubGlobal("fetch", fetch);
  await testDevice.api.previewTrigger("t1");
  await testDevice.api.fireTrigger("t1");
  expect(fetch.mock.calls.map(([url, init]) => [url, JSON.parse(String(init?.body))])).toEqual([
    ["/api/v1/triggers/t1/test", { dry_run: true }],
    ["/api/v1/triggers/t1/test", { dry_run: false }],
  ]);
  const page = await testDevice.api.triggerEvents("t1", null);
  await testDevice.api.triggerEvents("t1", page.meta.next_before);
  expect(fetch.mock.calls.at(-1)?.[0]).toBe("/api/v1/triggers/t1/events?limit=5&before=next");
});
test("filters device triggers and locks the switch on invalid targets", async () => {
  vi.spyOn(testDevice.api, "loadSnapshot").mockResolvedValue(sample);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([
    row,
    {
      ...row,
      name: "Archived",
      trigger_id: "t2",
      enabled: false,
      disabled_reason: "topic_archived",
    },
  ]);
  render(TriggersPage);
  expect(await screen.findByText("Watch load")).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: /Archived/ })).toBeDisabled();
  await fireEvent.click(screen.getByRole("button", { name: /Disabled 1/ }));
  expect(screen.queryByText("Watch load")).not.toBeInTheDocument();
  expect(screen.getByText("Archived")).toBeInTheDocument();
});
