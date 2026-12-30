import GithubAppCard from "../src/features/triggers/GithubAppCard.svelte";
import GithubDeletionGuide from "../src/features/triggers/GithubDeletionGuide.svelte";
import { toast } from "svelte-sonner";
import Toaster from "../src/lib/components/ui/sonner/sonner.svelte";
import { deviceContext } from "../src/device/context";
import WebhookUrl from "../src/features/triggers/WebhookUrl.svelte";
import { ApiError } from "../src/api/errors";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/svelte";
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
test("uses inclusive thresholds and combines readings", () => {
  const config = { ...row.source_config, memory_percent: 85 };
  expect(matches(config, sample)).toBe(true);
  expect(matches({ ...config, match_mode: "all" }, sample)).toBe(false);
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
    expect(screen.getByRole("heading", { name: /^2\s*Deliver to$/ })).toBeTruthy();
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
test("shows bot avatars with a topic suffix only for topic destinations", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "githubApps").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([
    row,
    { ...row, trigger_id: "t2", delivery_topic_id: "release", topic_title: "Release notes" },
  ]);
  render(TriggersPage);
  for (const label of ["Operations", "Operations #Release notes"]) {
    const target = await screen.findByText(label);
    await waitFor(() => expect(target.previousElementSibling?.querySelector(".eyes")).toBeTruthy());
  }
});

test("filters device triggers and locks the switch on invalid targets", async () => {
  vi.spyOn(testDevice.api, "githubApps").mockResolvedValue([]);
  const snapshot = vi.spyOn(testDevice.api, "loadSnapshot");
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
  expect(snapshot).not.toHaveBeenCalled();
  expect(screen.getByText("2 triggers")).toBeTruthy();
  expect(screen.getByRole("switch", { name: /Archived/ })).toBeDisabled();
  await fireEvent.click(screen.getByRole("button", { name: /Disabled 1/ }));
  expect(screen.queryByText("Watch load")).not.toBeInTheDocument();
  expect(screen.getByText("Archived")).toBeInTheDocument();
});

const webhook: Trigger = {
  ...row,
  source_kind: "webhook",
  name: "Releases",
  trigger_id: "hook",
  phase: null,
  poll_interval_sec: null,
  cooldown_sec: 0,
  source_config: {
    preset: "generic",
    auth: { mode: "hmac_sha256", secret_name: "gh" },
  },
  webhook: {
    hook_url: "https://example.org/hooks/token",
    last_received_at: null,
    last_auth_error: null,
    last_auth_error_at: null,
  },
};
test("catalog shows only implemented sources, orders local sources first and searches both languages", async () => {
  githubMocks();
  render(TriggersPage, { props: { creating: true } });
  const input = screen.getByRole("searchbox", { name: "Search sources" });
  expect(input).toHaveFocus();
  expect(screen.queryByText("Common scenarios")).toBeNull();
  expect(
    screen.getAllByRole("button", { name: /^Add / }).map((e) => e.getAttribute("aria-label")),
  ).toEqual([
    "Add Device load",
    "Add File and directory changes",
    "Add Sentry",
    "Add RSS / Atom / JSON Feed",
    "Add Generic Webhook",
    "Add GitHub",
    "Add Stripe",
    "Add Linear",
    "Add Paddle",
    "Add Shopify",
    "Add X",
  ]);
  await fireEvent.click(screen.getByRole("tab", { name: "Monitoring & local" }));
  expect(screen.getByRole("button", { name: "Add Sentry" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add GitHub" })).toBeNull();
  expect(screen.getByRole("button", { name: "Add Generic Webhook" })).toBeTruthy();
  await fireEvent.input(input, { target: { value: "磁盘" } });
  expect(screen.getAllByRole("button", { name: /^Add / })).toHaveLength(1);
  await fireEvent.input(input, { target: { value: "missing" } });
  expect(screen.getByRole("status")).toHaveTextContent("missing");
  expect(screen.getByRole("button", { name: "Use Webhook instead" })).toBeTruthy();
});
test("empty list offers the source catalog without templates", async () => {
  githubMocks();
  render(TriggersPage);
  expect(await screen.findByText("Choose a source")).toBeTruthy();
  expect(screen.queryByText("CI failure")).toBeNull();
  expect(screen.queryByText("High CPU usage")).toBeNull();
});
test("switches load presets without overwriting a custom name", async () => {
  githubMocks();
  render(TriggerForm, { props: { kind: "system_load" } });
  await fireEvent.click(screen.getByText("Low disk space"));
  expect(screen.getByDisplayValue("Low disk space")).toBeTruthy();
  expect(screen.getByRole("spinbutton", { name: "Disk %" })).toHaveValue(90);
  expect(screen.getByRole("combobox", { name: "Sustain for" })).toHaveTextContent("10 min");
  expect(screen.getByRole("combobox", { name: "Cooldown" })).toHaveTextContent("6 h");
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "My device" } });
  await fireEvent.click(screen.getByText("High CPU usage"));
  expect(screen.getByDisplayValue("My device")).toBeTruthy();
  expect(screen.getByRole("spinbutton", { name: "CPU %" })).toHaveValue(90);
  expect(screen.queryByRole("spinbutton", { name: "Disk %" })).toBeNull();
  expect(screen.getByRole("combobox", { name: "Sustain for" })).toHaveTextContent("5 min");
});
test("hides load presets when editing", () => {
  githubMocks();
  render(TriggerForm, { props: { row } });
  expect(screen.queryByText("Quick presets")).toBeNull();
});
test("switches X rules and default names", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
  render(TriggerForm, { props: { kind: "x_stream" } });
  for (const [title, rule] of [
    ["Brand or keyword mention", '"Pontia" -is:retweet'],
    ["Track account posts", "from:github -is:retweet"],
  ] as const) {
    await fireEvent.click(screen.getByText(title));
    expect(screen.getByDisplayValue(title)).toBeTruthy();
    expect(screen.getByPlaceholderText("from:username -is:retweet")).toHaveValue(rule);
  }
});
test.each([
  ["New issue", "issues", "opened"],
  ["New PR", "pull_request", "opened"],
  ["New release", "release", "published"],
])("applies GitHub preset %s", async (title, event, action) => {
  githubMocks();
  render(TriggerForm, { props: { kind: "github" } });
  await fireEvent.click(await screen.findByText(title));
  expect(screen.getByDisplayValue(title)).toBeTruthy();
  expect(screen.getByRole("button", { name: `Remove ${event}` })).toBeVisible();
  expect(screen.getByRole("button", { name: `Remove ${action}` })).toBeVisible();
});
test("applies CI filters and retains the connected GitHub app", async () => {
  githubMocks();
  render(TriggerForm, { props: { kind: "github" } });
  await fireEvent.click(await screen.findByText("CI failure"));
  expect(await screen.findByText("CI failure", { selector: "button" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  expect(screen.getByDisplayValue("CI failure")).toBeTruthy();
  expect(screen.getByLabelText("Run conclusions")).toHaveTextContent("failure, timed_out");
  expect(screen.getByRole("combobox", { name: "Switch GitHub App" })).toHaveTextContent(app.name);
});
test("applies GitHub signature fields to a generic webhook", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
  render(TriggerForm, { props: { kind: "webhook" } });
  expect(screen.getByRole("heading", { name: /^1\s*Signature verification$/ })).toBeTruthy();
  expect(screen.getByRole("heading", { name: /^2\s*Deliver to$/ })).toBeTruthy();
  await fireEvent.click(screen.getByText("Use GitHub repository signature format"));
  expect(screen.getByLabelText("Signature header")).toHaveValue("x-hub-signature-256");
  expect(screen.getByLabelText("Prefix")).toHaveValue("sha256=");
});
test("creates a local path watch with a directory filter", async () => {
  mockTargets();
  const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("offline"));
  render(TriggerForm, { props: { kind: "path_watch" } });
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  const save = screen.getByRole("button", { name: "Create trigger" });
  await fireEvent.input(screen.getByLabelText("Absolute path"), { target: { value: "relative" } });
  expect(save).toBeDisabled();
  await fireEvent.input(screen.getByLabelText("Absolute path"), {
    target: { value: "/srv/reports" },
  });
  await fireEvent.input(screen.getByLabelText("Extension (optional)"), {
    target: { value: "csv" },
  });
  await fireEvent.click(save);
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({
      source_kind: "path_watch",
      source_config: { path: "/srv/reports", filename: null, extension: "csv" },
      poll_interval_sec: 15,
      cooldown_sec: 0,
    }),
  );
});
test("edits the interval without resetting the watched path", async () => {
  mockTargets();
  const update = vi.spyOn(testDevice.api, "updateTrigger").mockRejectedValue(new Error("offline"));
  const watch: Trigger = {
    ...row,
    source_kind: "path_watch",
    source_config: { path: "/srv/reports", filename: null, extension: "csv" },
    poll_interval_sec: 15,
  };
  render(TriggerForm, { props: { row: watch } });
  expect(screen.getByLabelText("Absolute path")).toHaveValue("/srv/reports");
  await fireEvent.input(screen.getByLabelText("Check interval (seconds)"), {
    target: { value: "30" },
  });
  const save = screen.getByRole("button", { name: "Save" });
  await waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  expect(update).toHaveBeenCalledWith(row.trigger_id, { poll_interval_sec: 30 });
});
test("Sentry explains how to connect alerts and shows the existing endpoint", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
  const sentry: Trigger = {
    ...webhook,
    source_kind: "sentry",
    source_config: { secret_name: "" },
    enabled: false,
  };
  render(TriggerForm, { props: { row: sentry } });
  expect(screen.getByLabelText("Webhook URL")).toHaveValue(webhook.webhook.hook_url);
  expect(screen.getByText(/Internal Integration.*Alert Rule Action/)).toBeTruthy();
});
test.each([
  ["paddle", "Paddle signing secret"],
  ["shopify", "Shopify signing secret"],
  ["sentry", "Sentry Client Secret"],
] as const)("%s imports the signing secret without event filters", async (kind, label) => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "createTriggerSecret").mockResolvedValue({ name: "billing" });
  const create = vi
    .spyOn(testDevice.api, "createTrigger")
    .mockRejectedValue(new ApiError("missing", "remote_access_required", 409));
  render(TriggerForm, { props: { kind } });
  await fireEvent.click(await screen.findByRole("button", { name: "New secret" }));
  await fireEvent.input(screen.getByRole("textbox", { name: "Trigger secret name" }), {
    target: { value: "billing" },
  });
  const add = screen.getByRole("button", { name: "Add" });
  expect(add).toBeDisabled();
  await fireEvent.input(screen.getByLabelText(label), {
    target: { value: "example" },
  });
  await fireEvent.click(add);
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({ source_kind: kind, source_config: { secret_name: "billing" } }),
  );
});
test("creates a webhook with a separate secret", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "loadSnapshot").mockResolvedValue(sample);
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["gh"]);
  const add = vi.spyOn(testDevice.api, "createTriggerSecret").mockResolvedValue({ name: "deploy" });
  const create = vi
    .spyOn(testDevice.api, "createTrigger")
    .mockRejectedValue(new ApiError("missing", "remote_access_required", 409));
  render(TriggerForm, { props: { kind: "webhook" } });
  expect(screen.queryByText("Preset")).toBeNull();
  await fireEvent.click(await screen.findByRole("button", { name: "New secret" }));
  expect(screen.getByRole("combobox", { name: "Trigger secret name" })).toBeDisabled();
  await fireEvent.input(screen.getByRole("textbox", { name: "Trigger secret name" }), {
    target: { value: "deploy" },
  });
  await fireEvent.input(screen.getByLabelText("Secret value (optional)"), {
    target: { value: "test-value" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Add" }));
  expect(add).toHaveBeenCalledWith({ name: "deploy", value: "test-value" });
  expect(screen.queryByRole("spinbutton")).toBeNull();
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
  expect(create).toHaveBeenCalledWith({
    name: "Webhook",
    source_kind: "webhook",
    source_config: {
      preset: "generic",
      auth: { mode: "hmac_sha256", secret_name: "deploy" },
    },
    cooldown_sec: 0,
    action_config: { note: null },
    delivery_target_kind: "bot",
    delivery_target_id: "writer",
    delivery_topic_id: null,
  });
});
test("reads only on demand, copies while hidden and clears the value on selection", async () => {
  mockTargets();
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["gh", "rotated"]);
  const read = vi
    .spyOn(testDevice.api, "revealTriggerSecret")
    .mockResolvedValue({ name: "gh", value: "private-value" });
  render(TriggerForm, { props: { row: webhook } });
  const copy = await screen.findByRole("button", { name: "Copy secret" });
  expect(read).not.toHaveBeenCalled();
  await fireEvent.click(copy);
  await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith("private-value"));
  expect(screen.queryByText("private-value")).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "Reveal secret" }));
  expect(await screen.findByText("private-value")).toBeTruthy();
  expect(read).toHaveBeenCalledWith("gh", expect.any(AbortSignal));
  await fireEvent.click(screen.getByRole("combobox", { name: "Trigger secret name" }));
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "rotated" }), {
    pointerType: "mouse",
  });
  expect(screen.queryByText("private-value")).toBeNull();
  expect(read).toHaveBeenCalledTimes(2);
});

test("lists remote secrets and allows hiding a newly generated value", async () => {
  mockTargets();
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const list = vi
    .spyOn(testDevice.api, "triggerSecrets")
    .mockResolvedValueOnce(["gh"])
    .mockResolvedValue(["gh", "deploy"]);
  const add = vi.spyOn(testDevice.api, "createTriggerSecret").mockResolvedValue({ name: "deploy" });
  render(TriggerForm, {
    props: { row: webhook },
    context: new Map([[deviceContext, { ...testDevice, id: "remote", api: testDevice.api }]]),
  });
  await fireEvent.click(await screen.findByRole("button", { name: "New secret" }));
  expect(list).toHaveBeenCalled();
  await fireEvent.input(screen.getByRole("textbox", { name: "Trigger secret name" }), {
    target: { value: "deploy" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Add" }));
  const generated = (await screen.findByText(/^[A-Za-z0-9+/]{43}=$/)).textContent!;
  expect(add).toHaveBeenCalledWith({ name: "deploy", value: generated });
  expect(await screen.findByRole("combobox", { name: "Trigger secret name" })).toHaveTextContent(
    "deploy",
  );
  await fireEvent.click(screen.getByRole("button", { name: "Copy secret" }));
  expect(writeText).toHaveBeenCalledWith(generated);
  await fireEvent.click(screen.getByRole("button", { name: "Hide secret" }));
  expect(screen.queryByText(generated)).toBeNull();
});

test.each([
  [403, /permission/],
  [500, /Could not load secrets/],
] as const)("explains secret list failure %s", async (status, message) => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockRejectedValue(
    new ApiError("failed", "error", status),
  );
  render(TriggerForm, { props: { row: webhook } });
  expect(await screen.findByText(message)).toBeTruthy();
  expect(screen.getByLabelText("Trigger secret name")).toHaveValue("gh");
});

test("validates Basic Auth usernames and saves only the password secret name", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["gh"]);
  const update = vi.spyOn(testDevice.api, "updateTrigger").mockRejectedValue(new Error("stop"));
  render(TriggerForm, { props: { row: webhook } });
  await fireEvent.click(screen.getByRole("button", { name: "HTTP Basic Auth" }));
  const username = screen.getByLabelText("Username");
  const save = screen.getByRole("button", { name: "Save" });
  expect(save).toBeDisabled();
  await fireEvent.input(username, { target: { value: "a:b" } });
  expect(save).toBeDisabled();
  await fireEvent.input(username, { target: { value: "ci" } });
  await vi.waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  expect(update).toHaveBeenCalledWith("hook", {
    source_config: {
      ...webhook.source_config,
      auth: { mode: "basic_auth", secret_name: "gh", username: "ci" },
    },
  });
});

test("switches to token authentication and preserves the secret and exact prefix", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["gh"]);
  const update = vi.spyOn(testDevice.api, "updateTrigger").mockRejectedValue(new Error("stop"));
  render(TriggerForm, { props: { row: webhook } });
  await fireEvent.click(screen.getByRole("button", { name: "Token Header" }));
  expect(screen.queryByLabelText("Signature header")).toBeNull();
  const header = screen.getByLabelText("Token header name");
  expect(header).toHaveAttribute("placeholder", "X-Webhook-Token");
  await fireEvent.input(header, { target: { value: "Authorization" } });
  await fireEvent.input(screen.getByLabelText("Prefix"), { target: { value: "Bearer " } });
  const save = screen.getByRole("button", { name: "Save" });
  await vi.waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  expect(update).toHaveBeenCalledWith("hook", {
    source_config: {
      ...webhook.source_config,
      auth: { mode: "header_token", secret_name: "gh", header: "Authorization", prefix: "Bearer " },
    },
  });
});

test("preserves HMAC authentication when changing the secret", async () => {
  mockTargets();
  const snapshot = vi.spyOn(testDevice.api, "loadSnapshot");
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["gh", "rotated"]);
  const update = vi.spyOn(testDevice.api, "updateTrigger").mockRejectedValue(new Error("stop"));
  render(TriggerForm, { props: { row: webhook } });
  expect(screen.queryByRole("heading", { name: "Source" })).toBeNull();
  expect(screen.queryByRole("button", { name: /Change source/ })).toBeNull();
  expect(screen.queryByText("Preset")).toBeNull();
  await fireEvent.click(await screen.findByRole("combobox", { name: "Trigger secret name" }));
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "rotated" }), {
    pointerType: "mouse",
  });
  const save = screen.getByRole("button", { name: "Save" });
  await vi.waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  expect(update).toHaveBeenCalledWith("hook", {
    source_config: {
      ...webhook.source_config,
      auth: { mode: "hmac_sha256", secret_name: "rotated" },
    },
  });
  expect(snapshot).not.toHaveBeenCalled();
});
test("copies the detail URL and confirms rotation before replacing it", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const replace = vi.spyOn(testDevice.api, "rotateWebhookUrl").mockResolvedValue(webhook);
  render(WebhookUrl, { props: { id: "hook", info: webhook.webhook! } });
  await fireEvent.click(screen.getByRole("button", { name: "Copy" }));
  expect(writeText).toHaveBeenCalledWith(webhook.webhook!.hook_url);
  const rotate = () => fireEvent.click(screen.getByRole("button", { name: "Rotate URL" }));
  await rotate();
  expect(replace).not.toHaveBeenCalled();
  await rotate();
  expect(replace).toHaveBeenCalledWith("hook");
});
test("keeps dashboard credentials when trigger secret access is denied", async () => {
  const auth = vi.spyOn(testDevice.access, "handleApiAuthenticationFailure");
  const fetch = vi.fn(async () =>
    Response.json({ error: { code: "forbidden", message: "loopback only" } }, { status: 403 }),
  );
  vi.stubGlobal("fetch", fetch);
  await expect(testDevice.api.triggerSecrets()).rejects.toMatchObject({ status: 403 });
  expect(auth).not.toHaveBeenCalled();
  expect(fetch).toHaveBeenCalledWith("/api/v1/trigger-secrets", expect.anything());
});
test("posts to the webhook URL endpoints without sending the trigger configuration", async () => {
  const fetch = vi.fn(async () => Response.json({ data: webhook }));
  vi.stubGlobal("fetch", fetch);
  await testDevice.api.rotateWebhookUrl("a/b");
  expect(fetch).toHaveBeenCalledWith(
    "/api/v1/triggers/a%2Fb/webhook/rotate",
    expect.objectContaining({ method: "POST", body: undefined }),
  );
});

const app = {
  app_record_id: "ghapp_1",
  name: "pontia-example",
  installation_count: 1,
  subscribed_events: null,
  installed_repos: ["acme/api", "acme/ui"],
  install_url: "https://github.com/apps/example/installations/new",
  settings_url: "https://github.com/settings/apps/example",
  webhook: {
    trigger_count: 3,
    last_ping_at: null,
    last_received_at: null,
    last_auth_error: null,
  },
};
function githubMocks() {
  mockTargets();
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "loadSnapshot").mockResolvedValue(sample);
  const apps = vi.spyOn(testDevice.api, "githubApps").mockResolvedValue([app]);
  const probe = vi
    .spyOn(testDevice.api, "webhookReadiness")
    .mockResolvedValue({ remote_ready: true, edge_online: true });
  const refresh = vi.spyOn(testDevice.api, "refreshGithub").mockResolvedValue(app);
  return { apps, probe, refresh };
}
async function githubForm() {
  return render(TriggerForm, { props: { kind: "github" } });
}
function expectGithubStep(current: number) {
  const list = screen.getByRole("list", { name: "GitHub settings" });
  const steps = within(list).getAllByRole("listitem");
  expect(steps).toHaveLength(3);
  expect(steps[current - 1]).toHaveAttribute("aria-current", "step");
  expect(within(list).queryAllByText("Completed")).toHaveLength(current - 1);
}
test("checks remote access, posts only the manifest and restores the draft on completion", async () => {
  const { apps, probe, refresh } = githubMocks();
  apps.mockResolvedValue([]);
  probe.mockResolvedValueOnce({ remote_ready: false, edge_online: false });
  const session = {
    action_url: "https://github.com/settings/apps/new?state=abc",
    manifest: { name: "example", hook_attributes: { url: "private-url" } },
  };
  vi.spyOn(testDevice.api, "prepareGithub").mockResolvedValue(session);
  const submit = vi.spyOn(HTMLFormElement.prototype, "submit").mockImplementation(function (
    this: HTMLFormElement,
  ) {
    expect(this.method).toBe("post");
    expect(this.action).toBe(session.action_url);
    expect([...new FormData(this)]).toEqual([["manifest", JSON.stringify(session.manifest)]]);
  });
  const form = await githubForm();
  await screen.findByText("pontia login && pontia remote enable");
  expectGithubStep(1);
  expect(screen.getByRole("heading", { name: /^1\s*GitHub settings$/ })).toBeTruthy();
  expect(screen.getByRole("heading", { name: /^3\s*Deliver to$/ })).toBeTruthy();
  expect(screen.getByText(/Return to GitHub/)).toBeTruthy();
  expect(screen.getByRole("button", { name: /Create on GitHub/ })).toBeDisabled();
  await fireEvent.click(screen.getByText("Retry"));
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "New PR" } });
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByText(/Create on GitHub/));
  expect(submit).toHaveBeenCalledOnce();
  expect(JSON.stringify(sessionStorage)).not.toContain("private-url");
  form.unmount();
  const pending = { ...app, installation_count: 0, installed_repos: [] };
  apps.mockResolvedValue([pending]);
  const complete = vi.spyOn(testDevice.api, "completeGithub").mockImplementation(async () => {
    expect(location.search).toBe("");
    return pending;
  });
  history.replaceState(null, "", "?github_callback=1&code=demo&state=abc");
  render(TriggersPage, { props: { creating: true } });
  await screen.findByText(/Install on GitHub/);
  expectGithubStep(2);
  expect(refresh).not.toHaveBeenCalled();
  expect(complete).toHaveBeenCalledWith({ code: "demo", state: "abc" });
  expect(screen.getByDisplayValue("New PR")).toBeTruthy();
  expect(screen.getByRole("button", { name: /Deliver to.*writer/ })).toBeTruthy();
  expect(screen.getByText("Create trigger")).toBeDisabled();
});
async function githubOption(field: string, name: string) {
  await fireEvent.click(screen.getByRole("combobox", { name: field }));
  return screen.findByRole("option", { name });
}

async function chooseGithubOption(field: string, name: string) {
  const option = await githubOption(field, name);
  await fireEvent.pointerUp(option, { pointerType: "mouse" });
  expect(option).toHaveAttribute("aria-selected", "true");
  await fireEvent.keyDown(document, { key: "Escape" });
}

async function openGithubOrganization(orgs: { login: string }[]) {
  githubMocks().apps.mockResolvedValue([]);
  vi.spyOn(testDevice.api, "githubOrgs").mockResolvedValue(orgs);
  const prepare = vi
    .spyOn(testDevice.api, "prepareGithub")
    .mockRejectedValue(new Error("cancelled"));
  await githubForm();
  await fireEvent.click(await screen.findByRole("button", { name: "Organization" }));
  return prepare;
}

test("creates an app for the selected organization or switches back to personal ownership", async () => {
  const prepare = await openGithubOrganization([{ login: "octo" }, { login: "acme" }]);
  expect(screen.getByRole("button", { name: /Create on GitHub/ })).toBeDisabled();
  await chooseGithubOption("Organization login", "acme");
  await fireEvent.click(screen.getByRole("button", { name: /Create on GitHub/ }));
  expect(prepare).toHaveBeenCalledWith(expect.objectContaining({ org: "acme" }));
  await fireEvent.click(await screen.findByRole("button", { name: "Personal account" }));
  await fireEvent.click(screen.getByRole("button", { name: /Create on GitHub/ }));
  expect(prepare).toHaveBeenLastCalledWith(expect.objectContaining({ org: undefined }));
});

test.each([true, false])(
  "accepts a manual organization with suggestions available: %s",
  async (available) => {
    const prepare = await openGithubOrganization(available ? [{ login: "octo" }] : []);
    if (available) await chooseGithubOption("Organization login", "Enter another organization");
    const input = screen.getByRole("textbox", { name: "Organization login" });
    await fireEvent.input(input, { target: { value: "  " } });
    expect(screen.getByRole("button", { name: /Create on GitHub/ })).toBeDisabled();
    await fireEvent.input(input, { target: { value: " other-org " } });
    await fireEvent.click(screen.getByRole("button", { name: /Create on GitHub/ }));
    expect(prepare).toHaveBeenCalledWith(expect.objectContaining({ org: "other-org" }));
  },
);

test("connecting another app preserves the active app and event selection on cancel", async () => {
  githubMocks();
  await githubForm();
  await fireEvent.click(await screen.findByText("New PR"));
  await fireEvent.pointerUp(await githubOption("Switch GitHub App", "Connect another app…"), {
    pointerType: "mouse",
  });
  await screen.findByRole("button", { name: /Create on GitHub/ });
  await fireEvent.click(screen.getAllByRole("button", { name: "Cancel" }).at(-1)!);
  expect(screen.queryByRole("button", { name: /Create on GitHub/ })).toBeNull();
  expect(screen.getByRole("combobox", { name: "Switch GitHub App" })).toHaveTextContent(app.name);
  expect(screen.getByRole("button", { name: "Remove pull_request" })).toBeVisible();
});

test("filters GitHub repositories without losing selections and clears the query on close", async () => {
  githubMocks();
  await githubForm();
  const input = await screen.findByRole("combobox", { name: /Repositories/ });
  await fireEvent.click(input);
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "acme/api" }), {
    pointerType: "mouse",
  });
  await fireEvent.input(input, { target: { value: "UI" } });
  expect(screen.queryByRole("option", { name: "acme/api" })).toBeNull();
  const ui = screen.getByRole("option", { name: "acme/ui" });
  await fireEvent.keyDown(input, { key: "ArrowDown" });
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(ui).toHaveAttribute("aria-selected", "true");
  await fireEvent.keyDown(input, { key: "Backspace" });
  expect(screen.getByRole("button", { name: "Remove acme/api" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Remove acme/ui" })).toBeVisible();
  await fireEvent.keyDown(input, { key: "Escape" });
  expect(input).toHaveValue("");
  await fireEvent.click(input);
  expect(await screen.findAllByRole("option", { name: /acme/, selected: true })).toHaveLength(2);
  await fireEvent.keyDown(input, { key: "Escape" });
  await fireEvent.keyDown(input, { key: "Backspace" });
  expect(screen.queryByRole("button", { name: "Remove acme/ui" })).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "Remove acme/api" }));
  expect(input).toHaveFocus();
  expect(input).toHaveAttribute("placeholder", "Any");
});

test("searches GitHub events and actions and drops actions when their event is removed", async () => {
  githubMocks();
  await githubForm();
  await fireEvent.click(await screen.findByText("New PR"));
  const events = screen.getByRole("combobox", { name: "Events" });
  await fireEvent.input(events, { target: { value: "RELEASE" } });
  expect(screen.queryByRole("option", { name: "push" })).toBeNull();
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "release" }), {
    pointerType: "mouse",
  });
  await fireEvent.keyDown(events, { key: "Escape" });
  const actions = screen.getByRole("combobox", { name: "Actions optional" });
  await fireEvent.input(actions, { target: { value: "PUBLISH" } });
  expect(screen.queryByRole("option", { name: "merged" })).toBeNull();
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "published" }), {
    pointerType: "mouse",
  });
  await fireEvent.keyDown(actions, { key: "Escape" });
  expect(screen.getByRole("button", { name: "Remove published" })).toBeVisible();
  await fireEvent.keyDown(events, { key: "Backspace" });
  expect(screen.queryByRole("button", { name: "Remove published" })).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "Remove opened" }));
  expect(actions).toHaveAttribute("placeholder", "Any");
});

test("fetches repositories once on installation return before the webhook arrives", async () => {
  const { apps, refresh } = githubMocks();
  const pending = { ...app, installation_count: 0, installed_repos: [] };
  apps.mockResolvedValue([{ ...app, app_record_id: "ghapp_2", name: "other" }, pending]);
  history.replaceState(null, "", "?github_installed=1&app=ghapp_1&setup_action=install");
  render(TriggersPage, { props: { creating: true } });
  await screen.findByRole("combobox", { name: "Repositories optional" });
  await githubOption("Repositories optional", "acme/api");
  expectGithubStep(3);
  expect(refresh).toHaveBeenCalledOnce();
  expect(refresh).toHaveBeenCalledWith(app.app_record_id, expect.any(AbortSignal));
});

test("leaves a failed installation refresh available for manual retry", async () => {
  const { apps, refresh } = githubMocks();
  apps.mockResolvedValue([{ ...app, installed_repos: [] }]);
  refresh.mockRejectedValueOnce(new Error("offline"));
  history.replaceState(null, "", "?github_installed=1&app=ghapp_1&setup_action=install");
  render(TriggersPage, { props: { creating: true } });
  await screen.findByText(/Could not refresh GitHub/);
  expect(refresh).toHaveBeenCalledOnce();
  await fireEvent.click(screen.getByText("Refresh"));
  await screen.findByRole("combobox", { name: "Repositories optional" });
  expect(refresh).toHaveBeenCalledTimes(2);
});

test("restores the installed app, limits filters by event and saves only selected repos", async () => {
  const { refresh } = githubMocks();
  const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("stop"));
  history.replaceState(
    null,
    "",
    "?github_installed=1&app=ghapp_1&installation_id=123&setup_action=install",
  );
  render(TriggersPage, { props: { creating: true } });
  await screen.findByText(app.name, { selector: "strong" });
  expectGithubStep(3);
  expect(refresh).not.toHaveBeenCalled();
  expect(location.search).toBe("");
  await fireEvent.click(screen.getByText("CI failure"));
  expect(screen.getByLabelText("Run conclusions")).toHaveTextContent("failure, timed_out");
  await githubOption("Actions optional", "completed");
  expect(screen.queryByRole("option", { name: "merged" })).toBeNull();
  await fireEvent.keyDown(document, { key: "Escape" });
  await fireEvent.click(screen.getByText("More settings"));
  await fireEvent.click(screen.getByLabelText("Ignore bots"));
  await fireEvent.click(screen.getByText("New PR"));
  expect(screen.getByLabelText("Run conclusions")).toBeVisible();
  expect(screen.getByText("CI failure")).toHaveAttribute("aria-pressed", "true");
  await fireEvent.click(screen.getByText("CI failure"));
  expect(screen.queryByLabelText("Run conclusions")).toBeNull();
  await chooseGithubOption("Actions optional", "merged");
  expect(screen.queryByText("Enter repositories manually")).toBeNull();
  expect(screen.queryByRole("textbox", { name: /Repositories/ })).toBeNull();
  await chooseGithubOption("Repositories optional", "acme/api");
  await chooseGithubOption("Repositories optional", "acme/ui");
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByText("Create trigger"));
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({
      source_kind: "github",
      cooldown_sec: 0,
      source_config: {
        app_id: app.app_record_id,
        events: ["pull_request"],
        filters: {
          actions: ["opened", "merged"],
          repos: ["acme/api", "acme/ui"],
          ignore_bots: true,
        },
      },
    }),
  );
});
async function manage(name: string) {
  await fireEvent.pointerDown(await screen.findByRole("button", { name: "Manage app" }), {
    button: 0,
    pointerType: "mouse",
  });
  await fireEvent.click(await screen.findByRole("menuitem", { name }));
}

test("groups GitHub app actions beside the trigger connection status", async () => {
  render(GithubAppCard, { props: { app } });
  expect(screen.getByText("Installed on 2 repositories")).toBeVisible();
  expect(screen.queryByText(/Manage App repositories/)).toBeNull();
  await fireEvent.pointerDown(screen.getByRole("button", { name: "Manage app" }), {
    button: 0,
    pointerType: "mouse",
  });
  const menu = await screen.findByRole("menu");
  const items = within(menu).getAllByRole("menuitem");
  expect(
    Array.from(menu.querySelectorAll('[role="menuitem"], [role="separator"]'), (el) =>
      el.textContent?.trim(),
    ),
  ).toEqual([
    "Manage App repositories ↗",
    "GitHub App settings ↗",
    "",
    "Rotate URL",
    "Update secret",
    "",
    "Disconnect app",
  ]);
  for (const [index, url] of [app.install_url, app.settings_url].entries()) {
    expect(items[index]).toHaveAttribute("href", url);
    expect(items[index]).toHaveAttribute("target", "_blank");
    expect(items[index]).toHaveAttribute("rel", "noreferrer");
  }
  expect(items[4]).toHaveAttribute("data-variant", "destructive");
  await fireEvent.click(items[3]!);
  expect(await screen.findByLabelText("Update secret")).toHaveAttribute("type", "password");
});

test("opens repository authorization from the app menu and saves the trigger draft", async () => {
  githubMocks().apps.mockResolvedValue([{ ...app, install_url: "#authorize" }]);
  await githubForm();
  await screen.findByText(app.name, { selector: "strong" });
  expect(screen.queryByText(/Manage App repositories/)).toBeNull();
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "Review changes" } });
  await manage("Manage App repositories ↗");
  expect(location.hash).toBe("#authorize");
  expect(JSON.stringify(sessionStorage)).toContain("Review changes");
});

function expectDeletionLink(container: HTMLElement, settingsUrl: string, name: RegExp) {
  const guide = within(container);
  const link = guide.getByRole("link", { name });
  expect(link).toHaveAttribute("href", settingsUrl + "/advanced");
  expect(link).toHaveAttribute("target", "_blank");
}

test("keeps the settings link when no app-specific Advanced path can be derived", () => {
  const settingsUrl = "https://github.com/settings/apps";
  render(GithubDeletionGuide, { props: { settingsUrl } });
  expect(screen.getByRole("link")).toHaveAttribute("href", settingsUrl);
});

test("keeps the organization app deletion link after the disconnected app leaves the list", async () => {
  const { apps } = githubMocks();
  const settings_url = "https://github.com/organizations/acme/settings/apps/example";
  apps.mockResolvedValue([{ ...app, settings_url }]);
  vi.spyOn(testDevice.api, "unlinkGithub").mockResolvedValue({ data: null });
  render(Toaster);
  await githubForm();
  await manage("Disconnect app");
  const dialog = await screen.findByRole("alertdialog");
  expect(dialog).toHaveTextContent("This disconnects the app only on this device.");
  expect(dialog).not.toHaveTextContent("Delete GitHub App");
  expectDeletionLink(dialog, settings_url, /Delete the app on GitHub/);
  apps.mockResolvedValue([]);
  await fireEvent.click(within(dialog).getByText("Disconnect app"));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Manage app" })).toBeNull());
  const title = await screen.findByText(/pontia-example.*App disconnected/);
  const notification = title.closest<HTMLElement>("[data-sonner-toast]")!;
  expect(notification).toHaveTextContent(/The app stays on GitHub.*Delete GitHub App/);
  expectDeletionLink(notification, settings_url, /Open Advanced on GitHub/);
  expect(toast.getActiveToasts()).toContainEqual(
    expect.objectContaining({ duration: Infinity, closeButton: true }),
  );
  toast.dismiss();
});

test("shows rotated URLs, confirms rotation and requires separate consent for forced unlink", async () => {
  githubMocks();
  const sign = vi
    .spyOn(testDevice.api, "rotateGithubUrl")
    .mockResolvedValue({ ...app, webhook: { ...app.webhook, hook_url: "new-url" } });
  const unlink = vi
    .spyOn(testDevice.api, "unlinkGithub")
    .mockRejectedValue(new ApiError("used", "app_in_use", 409, false, { trigger_count: 4 }));
  await githubForm();
  await manage("Rotate URL");
  await screen.findByText(/all 3 linked triggers/);
  expect(sign).not.toHaveBeenCalled();
  await fireEvent.click(
    within(screen.getByRole("alertdialog")).getByRole("button", { name: "Rotate URL" }),
  );
  expect(sign).toHaveBeenCalledWith(app.app_record_id);
  await screen.findByDisplayValue("new-url");
  await fireEvent.click(screen.getByText("Close"));
  for (const confirm of [false, true]) {
    await manage("Disconnect app");
    await screen.findByText("This disconnects the app only on this device.");
    await fireEvent.click(within(screen.getByRole("alertdialog")).getByText("Disconnect app"));
    await screen.findByText("This will disconnect the app locally and disable 4 linked triggers.");
    const dialog = screen.getByRole("alertdialog");
    expect(dialog).not.toHaveTextContent("Delete GitHub App");
    expectDeletionLink(dialog, app.settings_url, /Delete the app on GitHub/);
    expect(unlink).toHaveBeenLastCalledWith(app.app_record_id, false);
    await fireEvent.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: confirm ? "Disable triggers and disconnect" : "Cancel",
      }),
    );
  }
  expect(unlink).toHaveBeenCalledTimes(3);
  expect(unlink).toHaveBeenLastCalledWith(app.app_record_id, true);
});

test("uses GitHub app management endpoints and accepts empty success envelopes", async () => {
  const fetch = vi.fn(async () => Response.json({ data: null }));
  vi.stubGlobal("fetch", fetch);
  await testDevice.api.githubSecret("a/b", "replacement");
  expect(fetch).toHaveBeenCalledWith(
    "/api/v1/triggers/github/apps/a%2Fb/secret",
    expect.objectContaining({ method: "POST", body: JSON.stringify({ value: "replacement" }) }),
  );
  await testDevice.api.unlinkGithub("a/b", true);
  expect(fetch).toHaveBeenLastCalledWith(
    "/api/v1/triggers/github/apps/a%2Fb?force=true",
    expect.objectContaining({ method: "DELETE" }),
  );
});
test("shows GitHub trigger filters", async () => {
  githubMocks();
  vi.mocked(testDevice.api.listTriggers).mockResolvedValue([
    {
      ...row,
      source_kind: "github",
      poll_interval_sec: null,
      source_config: {
        app_id: app.app_record_id,
        events: ["workflow_run"],
        filters: { branches: ["main"], conclusions: ["failure"], repos: ["acme/ui"] },
      },
    },
  ]);
  render(TriggersPage);
  expect(await screen.findByText(/workflow_run \(failure\) · main · acme\/ui/)).toBeTruthy();
});

test("uses cached GitHub permissions until manual refresh and retains them after failure", async () => {
  const { apps, refresh } = githubMocks();
  apps.mockResolvedValue([{ ...app, subscribed_events: ["push"] }]);
  refresh.mockResolvedValueOnce({
    ...app,
    installed_repos: ["org/live"],
    subscribed_events: ["push", "star"],
  });
  await githubForm();
  await screen.findByText("App subscriptions · push");
  expect(screen.queryByText("New PR")).toBeNull();
  expect(refresh).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByText("Refresh"));
  await screen.findByText("App subscriptions · push, star");
  expect(refresh).toHaveBeenCalledOnce();
  expect(refresh).toHaveBeenCalledWith(app.app_record_id, expect.any(AbortSignal));
  await vi.waitFor(() => expect(screen.queryByText("New PR")).toBeNull());
  await chooseGithubOption("Events", "star");
  refresh.mockRejectedValueOnce(new Error("offline"));
  await fireEvent.click(screen.getByText("Refresh"));
  await screen.findByText(/Could not refresh GitHub/);
  await chooseGithubOption("Repositories optional", "org/live");
  expect(screen.getByRole("button", { name: "Remove star" })).toBeVisible();
  expect(screen.queryByText("New PR")).toBeNull();
});

test("keeps saved repos removable without offering them when no repos are authorized", async () => {
  const { apps } = githubMocks();
  apps.mockResolvedValue([{ ...app, installed_repos: [] }]);
  render(TriggerForm, {
    props: {
      row: {
        ...row,
        source_kind: "github",
        poll_interval_sec: null,
        source_config: {
          app_id: app.app_record_id,
          events: ["push"],
          filters: { repos: ["org/old"] },
        },
      },
    },
  });
  await screen.findByText(/No repositories found/);
  expect(screen.getByRole("button", { name: /Manage App repositories/ })).toBeTruthy();
  await fireEvent.click(screen.getByRole("combobox", { name: /Repositories/ }));
  expect(screen.queryByRole("option", { name: "org/old" })).toBeNull();
  await fireEvent.keyDown(document, { key: "Escape" });
  await fireEvent.click(screen.getByRole("button", { name: "Remove org/old" }));
  expect(screen.queryByLabelText(/Repositories/)).toBeNull();
});

test("refreshes the edited app and ignores late results after switching", async () => {
  const { apps, refresh } = githubMocks();
  const other = { ...app, app_record_id: "ghapp_2", name: "other app" };
  apps.mockResolvedValue([app, other]);
  const pending = Promise.withResolvers<typeof app>();
  refresh.mockReturnValueOnce(pending.promise).mockResolvedValueOnce({
    ...app,
    installed_repos: ["org/current"],
    subscribed_events: ["push"],
  });
  render(TriggerForm, {
    props: {
      row: {
        ...row,
        source_kind: "github",
        poll_interval_sec: null,
        source_config: { app_id: other.app_record_id, events: ["issues"] },
      },
    },
  });
  await screen.findByText(other.name, { selector: "strong" });
  expect(refresh).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByText("Refresh"));
  await screen.findByText("Refreshing repositories and events…");
  expect(refresh).toHaveBeenCalledWith(other.app_record_id, expect.any(AbortSignal));
  await fireEvent.pointerUp(await githubOption("Switch GitHub App", app.name), {
    pointerType: "mouse",
  });
  await screen.findByText(app.name, { selector: "strong" });
  expect(refresh).toHaveBeenCalledOnce();
  expect(screen.queryByText("Refreshing repositories and events…")).toBeNull();
  await fireEvent.click(screen.getByText("Refresh"));
  await screen.findByText("App subscriptions · push");
  pending.resolve({ ...other, installed_repos: ["org/old"] });
  await githubOption("Repositories optional", "org/current");
  expect(screen.getByRole("button", { name: "Remove issues" })).toBeVisible();
  expect(screen.queryByText("org/old")).toBeNull();
});

test("creates an X stream with a device secret reference and no polling interval", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["x-key"]);
  const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("offline"));
  render(TriggerForm, { props: { kind: "x_stream" } });
  await fireEvent.click(await screen.findByRole("combobox", { name: "App-only Bearer Token" }));
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "x-key" }), {
    pointerType: "mouse",
  });
  await fireEvent.input(screen.getByPlaceholderText("from:username -is:retweet"), {
    target: { value: "pontia lang:en" },
  });
  await fireEvent.input(screen.getByRole("spinbutton"), { target: { value: "30" } });
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
  expect(create).toHaveBeenCalledWith({
    name: "X",
    source_kind: "x_stream",
    source_config: { secret_name: "x-key", rule: "pontia lang:en" },
    cooldown_sec: 30,
    action_config: { note: null },
    delivery_target_kind: "bot",
    delivery_target_id: "writer",
    delivery_topic_id: null,
  });
});

test.each([{ bot_id: "ops" }, { bot_id: "ops", topic_id: "review" }])(
  "prefills delivery and requests a creation notification for %o",
  async (origin) => {
    mockTargets();
    vi.spyOn(testDevice.api, "loadSnapshot").mockResolvedValue(sample);
    const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("stop"));
    render(TriggerForm, { props: { kind: "system_load", origin } });
    await fireEvent.click(screen.getByText("Low disk space"));
    await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
    expect(create).toHaveBeenCalledWith(
      expect.objectContaining({
        delivery_target_id: "ops",
        delivery_topic_id: origin.topic_id ?? null,
        notify_target: origin,
      }),
    );
  },
);

test.each(["stripe", "linear", "paddle", "shopify", "sentry", "webhook"] as const)(
  "creates a disabled %s endpoint without a secret",
  async (kind) => {
    mockTargets();
    vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
    const create = vi
      .spyOn(testDevice.api, "createTrigger")
      .mockRejectedValue(new Error("offline"));
    render(TriggerForm, { props: { kind } });
    expect(await screen.findByText(/Leave the secret blank/)).toBeTruthy();
    expect(screen.getByText("Awaiting signing secret")).toBeTruthy();
    await openPicker();
    await fireEvent.click(screen.getByRole("option", { name: "writer" }));
    await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
    expect(create).toHaveBeenCalledWith(
      expect.objectContaining({
        source_kind: kind,
        source_config:
          kind === "webhook"
            ? { preset: "generic", auth: { mode: "hmac_sha256", secret_name: "" } }
            : { secret_name: "" },
        disabled: true,
      }),
    );
  },
);
test("shows a pending webhook and locks its enable switch", async () => {
  vi.spyOn(testDevice.api, "githubApps").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([
    {
      ...webhook,
      enabled: false,
      source_config: { preset: "generic", auth: { mode: "hmac_sha256", secret_name: "" } },
    },
  ]);
  render(TriggersPage);
  expect(await screen.findByText("Awaiting signing secret")).toBeTruthy();
  expect(screen.getByRole("switch", { name: /Releases/ })).toBeDisabled();
});
test("Stripe exposes the endpoint and requires importing a signing secret", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue([]);
  const stripe: Trigger = {
    ...webhook,
    source_kind: "stripe",
    source_config: { secret_name: "" },
    enabled: false,
  };
  render(TriggerForm, { props: { row: stripe } });
  expect(screen.getByLabelText("Webhook URL")).toHaveValue(webhook.webhook.hook_url);
  await fireEvent.click(await screen.findByRole("button", { name: "New secret" }));
  await fireEvent.input(screen.getByRole("textbox", { name: "Trigger secret name" }), {
    target: { value: "stripe" },
  });
  expect(screen.getByRole("button", { name: "Add" })).toBeDisabled();
});

test("creates a Linear trigger with only a signing secret reference", async () => {
  mockTargets();
  vi.spyOn(testDevice.api, "triggerSecrets").mockResolvedValue(["linear-key"]);
  const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("offline"));
  render(TriggerForm, { props: { kind: "linear" } });
  await fireEvent.click(await screen.findByRole("combobox", { name: "Trigger secret name" }));
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "linear-key" }), {
    pointerType: "mouse",
  });
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  await fireEvent.click(screen.getByRole("button", { name: "Create trigger" }));
  expect(create).toHaveBeenCalledWith({
    name: "Linear",
    source_kind: "linear",
    source_config: { secret_name: "linear-key" },
    cooldown_sec: 0,
    action_config: { note: null },
    delivery_target_kind: "bot",
    delivery_target_id: "writer",
    delivery_topic_id: null,
  });
});

test("creates a feed with a keyword and the default interval", async () => {
  mockTargets();
  const create = vi.spyOn(testDevice.api, "createTrigger").mockRejectedValue(new Error("offline"));
  render(TriggerForm, { props: { kind: "rss" } });
  await openPicker();
  await fireEvent.click(screen.getByRole("option", { name: "writer" }));
  const save = screen.getByRole("button", { name: "Create trigger" });
  const url = screen.getByLabelText("Public feed URL");
  await fireEvent.input(url, { target: { value: "file:///tmp/feed" } });
  expect(save).toBeDisabled();
  await fireEvent.input(url, { target: { value: "https://example.org/feed" } });
  await fireEvent.input(screen.getByLabelText("Keyword (optional)"), { target: { value: "news" } });
  await fireEvent.click(save);
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({
      source_kind: "rss",
      source_config: { url: "https://example.org/feed", keyword: "news" },
      poll_interval_sec: 900,
      cooldown_sec: 0,
    }),
  );
});

test("edits the feed interval within bounds", async () => {
  mockTargets();
  const update = vi.spyOn(testDevice.api, "updateTrigger").mockRejectedValue(new Error("offline"));
  const feed: Trigger = {
    ...row,
    source_kind: "rss",
    source_config: { url: "https://example.org/feed", keyword: null },
    poll_interval_sec: 900,
  };
  render(TriggerForm, { props: { row: feed } });
  const interval = screen.getByLabelText(/Check interval/);
  const save = screen.getByRole("button", { name: "Save" });
  await fireEvent.input(interval, { target: { value: "299" } });
  expect(save).toBeDisabled();
  await fireEvent.input(interval, { target: { value: "86400" } });
  await waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  expect(update).toHaveBeenCalledWith(row.trigger_id, { poll_interval_sec: 86400 });
});

test("archived Bot deliveries stay disabled until the user enables them after restoring the Bot", async () => {
  vi.spyOn(testDevice.api, "githubApps").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([
    { ...row, enabled: false, disabled_reason: "bot_archived" },
    {
      ...row,
      name: "Old topic",
      trigger_id: "t2",
      enabled: false,
      disabled_reason: "bot_archived",
      delivery_topic_id: "old",
      topic_status: "archived",
    },
  ]);
  render(TriggersPage);
  const toggle = await screen.findByRole("switch", { name: /Watch load/ });
  expect(toggle).toBeDisabled();
  expect(screen.getAllByText(/Bot archived/).length).toBeGreaterThan(0);
  await waitFor(() => expect(testDevice.queryClient.getQueryData(["bots"])).toEqual([]));
  vi.mocked(testDevice.api.listBots).mockResolvedValue([bot("ops")]);
  await testDevice.queryClient.invalidateQueries({ queryKey: ["bots"] });
  await waitFor(() => expect(screen.getByRole("switch", { name: /Watch load/ })).toBeEnabled());
  expect(toggle).not.toBeChecked();
  expect(screen.getByRole("switch", { name: /Old topic/ })).toBeDisabled();
});
