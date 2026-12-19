import { CoworkApi } from "../../src/features/cowork/api";
import { readFileSync } from "node:fs";
import userEvent from "@testing-library/user-event";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/svelte";
import * as coworkContext from "../../src/features/cowork/context";
import * as hostContext from "../../src/device/hostContext";
import MyBotsDialog from "../../src/features/cowork/MyBotsDialog.svelte";
import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { cowork, coworkUpload, downloadFile } from "../../src/modes/public/cowork/client";
import { createSummaryStore } from "../../src/features/cowork/summaryStore.svelte";
import { connectTeamWs } from "../../src/modes/public/cowork/ws";
import { deliver, deliverSelfTrigger } from "../../src/modes/public/cowork/deliveryBridge";
import type { DashboardHost } from "../../src/device/hostContext";

const refresh = vi.hoisted(() => vi.fn());
vi.mock("../../src/modes/public/remoteAccessLoader.svelte", () => ({
  loadRemoteAccess: async () => ({ getCloudProfile: refresh }),
}));
const network = vi.fn<typeof fetch>();
const reply = (body: object, status = 200) => Response.json(body, { status });
const item = {
  request_id: "req",
  team_id: "team",
  owner_user_id: "me",
  target_device_id: "device",
  target_local_bot_id: "local",
  target_team_bot_id: "bot",
  latest_message_version: 3,
  target_bot_name: "Helper",
  channel_id: "general",
  channel_name: "general",
  source_message_id: "source",
  sender_user_id: "alice",
  sender_display_name: "Alice",
  sender_role: "member" as const,
  snapshot_body: "original",
  latest_body: "updated",
  source_edited: true,
  is_self_trigger: false,
  status: "pending" as const,
  created_at: "2026-12-02T00:00:00Z",
};
const card = {
  request_id: "req",
  source_message_id: "source",
  target_team_bot_id: "bot",
  latest_message_version: 3,
  status: "pending" as const,
  close_reason: null,
};
const send = vi.fn();
const uploadRequest = vi.fn();
const host = (state: string) =>
  ({
    devices: [
      {
        id: "device",
        state,
        coworkEnabled: true,
        runtime: {
          uploads: { uploadRequest },
          access: { apiSignal: (signal: AbortSignal) => signal },
          api: { sendBotMessage: send },
          queryClient: { getQueryData: () => [] },
        },
      },
    ],
  }) as unknown as DashboardHost;
beforeEach(() => {
  vi.resetAllMocks();
  vi.stubGlobal("fetch", network);
  Object.defineProperty(navigator, "locks", {
    configurable: true,
    value: { request: (_: string, run: () => Promise<void>) => run() },
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

test("concurrent 401s refresh once and replay the original credentialed requests", async () => {
  network
    .mockResolvedValueOnce(reply({}, 401))
    .mockResolvedValueOnce(reply({}, 401))
    .mockResolvedValueOnce(reply({ id: 1 }))
    .mockResolvedValueOnce(reply({ id: 2 }));
  const results = await Promise.all([
    cowork("/teams", { name: "One" }),
    cowork("/teams", { name: "Two" }),
  ]);
  expect(results).toEqual([{ id: 1 }, { id: 2 }]);
  expect(refresh).toHaveBeenCalledTimes(1);
  expect(network.mock.calls.slice(2)).toEqual(network.mock.calls.slice(0, 2));
  expect(network.mock.calls[0]).toEqual([
    "https://pontia.dev/api/cowork/teams",
    expect.objectContaining({ credentials: "include", method: "POST", body: '{"name":"One"}' }),
  ]);
});
test.each([
  [404, "Not Found"],
  [502, "<html>Bad gateway</html>"],
])("a non-JSON HTTP %i response preserves the Cowork error status", async (status, body) => {
  network.mockResolvedValue(new Response(body, { status }));
  const error = await cowork("/teams").catch((cause) => cause);
  expect(error).toBeInstanceOf(coworkContext.CoworkError);
  expect(error).toMatchObject({ status, message: `HTTP ${status}` });
});

test("download links preserve the issued ticket query string", async () => {
  const url = "/api/cowork/downloads?ticket=signed%2Bticket";
  network.mockResolvedValue(reply({ download_url: url }));
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  await downloadFile("team", "doc");
  const link = click.mock.contexts[0];
  expect(link.href).toBe("https://pontia.dev" + url);
  expect(link.referrerPolicy).toBe("no-referrer");
});

test("uploads use the issued token query string", async () => {
  const url = "/api/cowork/uploads?token=signed%2Btoken";
  network.mockResolvedValue(reply({ file_id: "doc", upload_url: url }));
  const open = vi.spyOn(XMLHttpRequest.prototype, "open");
  vi.spyOn(XMLHttpRequest.prototype, "send").mockImplementation(function (this: XMLHttpRequest) {
    Object.defineProperty(this, "status", { value: 200 });
    this.dispatchEvent(new Event("load"));
    this.dispatchEvent(new Event("loadend"));
  });
  await coworkUpload(
    "team",
    "general",
    new File(["abc"], "notes.txt"),
    new AbortController().signal,
    vi.fn(),
    vi.fn(),
  );
  expect(open).toHaveBeenCalledWith("PUT", "https://pontia.dev" + url);
});

test("a deduplicated upload reserves the digest and completes without a file transfer", async () => {
  network.mockResolvedValue(reply({ file_id: "existing", deduplicated: true, upload_url: null }));
  const file = new File(["abc"], "notes.txt", { type: "text/plain" });
  const reserved = vi.fn(),
    progress = vi.fn();
  await coworkUpload("one", "general", file, new AbortController().signal, reserved, progress);
  expect(JSON.parse(network.mock.calls[0][1]!.body as string)).toEqual({
    filename: "notes.txt",
    content_type: "text/plain",
    size_bytes: 3,
    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  });
  expect(reserved).toHaveBeenCalledWith("existing");
  expect(progress).toHaveBeenLastCalledWith(100);
});
test("a second 401 ends the request", async () => {
  network.mockImplementation(async () => reply({ error: "unauthorized" }, 401));
  await expect(cowork("/teams")).rejects.toMatchObject({ status: 401 });
  expect(network).toHaveBeenCalledTimes(2);
});
test("an offline target stays pending without verification or receipt", async () => {
  await expect(deliver(host("offline"), item, card)).rejects.toThrow();
  expect(network).not.toHaveBeenCalled();
  expect(send).not.toHaveBeenCalled();
});
test("a review version conflict prevents E2E delivery", async () => {
  network.mockResolvedValueOnce(reply({ error: "version_conflict" }, 409));
  await expect(deliver(host("online"), item, card)).rejects.toMatchObject({ status: 409 });
  expect(send).not.toHaveBeenCalled();
  expect(network).toHaveBeenCalledTimes(1);
});
test.each([400, 403, 404, 409, 410, 429, 503])(
  "a receipt HTTP %i only clears terminal failures",
  async (status) => {
    const key = coworkContext.receiptKey(item.request_id);
    const receipt = JSON.stringify({ local_bot_message_id: "accepted" });
    localStorage.setItem(key, receipt);
    network.mockResolvedValue(new Response("request failed", { status }));
    await expect(deliver(host("offline"), item, card)).rejects.toMatchObject({ status });
    expect(localStorage.getItem(key)).toBe(status === 429 || status === 503 ? receipt : null);
    localStorage.removeItem(key);
  },
);

const delivery = {
  request_id: "req",
  team_name: "Team",
  channel_kind: "dm",
  channel_name: null,
  sender_name: "Lee",
  body: "<raw>",
  owner_instruction: "note",
};
test("receipt retry after E2E acceptance reuses the exact receipt even offline", async () => {
  network
    .mockResolvedValueOnce(
      reply({
        attachments: [],
        ...delivery,
        target_device_id: "device",
        target_local_bot_id: "local",
      }),
    )
    .mockResolvedValueOnce(reply({ error: "unavailable" }, 503))
    .mockResolvedValueOnce(reply({ status: "delivered" }));
  send.mockResolvedValue({ id: "local-msg", status: "normal" });
  await expect(deliver(host("online"), item, card)).rejects.toMatchObject({ status: 503 });
  await deliver(host("offline"), item, card);
  expect(send.mock.calls).toEqual([["local", { cowork: delivery, files: [] }]]);
  const [, first, retry] = network.mock.calls;
  expect(first).toEqual(retry);
  expect(first[0]).toMatch(/\/receipt$/);
  expect(JSON.parse(String(first[1]?.body))).toEqual({
    target_team_bot_id: "bot",
    expected_message_version: 3,
    owner_instruction: "note",
    local_bot_message_id: "local-msg",
  });
});

test("an interrupted attachment resumes from the device offset and only the bot sees its path", async () => {
  const chunkSize = 1 << 20;
  const file = {
    id: "doc",
    filename: "a&b.txt",
    size_bytes: chunkSize + 2,
    sha256: "a".repeat(64),
  };
  const verify = () =>
    reply({
      ...delivery,
      attachments: [file],
      target_device_id: "device",
      target_local_bot_id: "local",
    });
  const bytes = new Uint8Array(file.size_bytes);
  bytes.fill(1, 0, chunkSize);
  bytes.set([2, 3], chunkSize);
  const download = () =>
    new Response(
      new ReadableStream({
        start(controller) {
          controller.enqueue(bytes.subarray(0, 3));
          controller.enqueue(bytes.subarray(3));
          controller.close();
        },
      }),
    );
  network
    .mockResolvedValueOnce(verify())
    .mockResolvedValueOnce(download())
    .mockResolvedValueOnce(verify())
    .mockResolvedValueOnce(download())
    .mockResolvedValueOnce(reply({ status: "delivered" }));
  const partial = { upload_id: "upload", size: file.size_bytes, offset: 0 };
  uploadRequest
    .mockResolvedValueOnce(partial)
    .mockResolvedValueOnce({ ...partial, offset: chunkSize })
    .mockRejectedValueOnce(new Error("disconnected"))
    .mockResolvedValueOnce({ ...partial, offset: chunkSize })
    .mockResolvedValueOnce({ ...partial, offset: file.size_bytes })
    .mockResolvedValueOnce({ completed: true, path: "/device/a&b.txt" });
  await expect(deliver(host("online"), item, card)).rejects.toThrow("disconnected");
  expect(send).not.toHaveBeenCalled();
  expect(network).toHaveBeenCalledTimes(2);
  send.mockResolvedValue({ id: "accepted", status: "normal" });
  await deliver(host("online"), item, card);
  const [create, first, , recreate, tail, complete] = uploadRequest.mock.calls;
  expect(recreate).toEqual(create);
  expect(new URLSearchParams(create[0]).get("sha256")).toBe(file.sha256);
  expect(create[1].headers["Idempotency-Key"]).toMatch(/^[0-9a-f-]{36}$/);
  expect(first[0]).toBe("/upload?offset=0");
  expect(first[1].body.byteLength).toBe(chunkSize);
  expect(new Uint8Array(first[1].body).every((b) => b === 1)).toBe(true);
  expect(tail[0]).toBe(`/upload?offset=${chunkSize}`);
  expect(Array.from(new Uint8Array(tail[1].body))).toEqual([2, 3]);
  expect(complete).toEqual(["/upload/complete", { method: "POST" }]);
  expect(send.mock.calls[0][1]).toEqual({
    cowork: delivery,
    files: [{ path: "/device/a&b.txt", name: "a&b.txt" }],
  });
  expect(JSON.parse(String(network.mock.calls.at(-1)?.[1]?.body))).toEqual({
    target_team_bot_id: "bot",
    expected_message_version: 3,
    local_bot_message_id: "accepted",
    owner_instruction: "note",
  });
});

test("explicit methods preserve JSON bodies, cancellation and empty responses", async () => {
  network.mockImplementation(async () => new Response(null, { status: 204 }));
  const signal = new AbortController().signal;
  await cowork("/default", { bot: null }, { method: "PUT", signal });
  await cowork("/bot", undefined, { method: "DELETE" });
  await cowork("/dismiss", undefined, { method: "POST" });
  expect(
    network.mock.calls.map(([url, init]) => [
      String(url).split("/cowork")[1],
      init?.method,
      init?.body,
    ]),
  ).toEqual([
    ["/default", "PUT", '{"bot":null}'],
    ["/bot", "DELETE", undefined],
    ["/dismiss", "POST", undefined],
  ]);
  expect(network.mock.calls[0][1]).toMatchObject({
    signal,
    headers: { "Content-Type": "application/json" },
  });
});

test("self-trigger returns the accepted local message ID or leaves an offline request pending", async () => {
  expect(await deliverSelfTrigger(host("offline"), "team", item)).toEqual({
    delivered: false,
    reason: "offline",
  });
  expect(network).not.toHaveBeenCalled();
  network
    .mockResolvedValueOnce(
      reply({
        attachments: [],
        ...delivery,
        target_device_id: "device",
        target_local_bot_id: "local",
      }),
    )
    .mockResolvedValueOnce(reply({ status: "delivered" }));
  send.mockResolvedValue({ id: "msg", status: "normal" });
  expect(await deliverSelfTrigger(host("online"), "team", item)).toEqual({
    delivered: true,
    localMessageId: "msg",
  });
  expect(send).toHaveBeenCalledWith("local", { cowork: delivery, files: [] });
  expect(JSON.parse(String(network.mock.calls[1][1]?.body))).toMatchObject({
    local_bot_message_id: "msg",
  });
});

test("the public dashboard permits the team presence socket on channel pages", () => {
  const headers = readFileSync("public/_headers", "utf8");
  const dashboardPolicy = headers.split("\n\n")[0];
  const sources = dashboardPolicy.match(/\bconnect-src ([^;]+)/)?.[1].split(/\s+/);
  expect(sources).toContain("wss://pontia.dev/api/cowork/teams/");
});

test("failed handshakes refresh once, then back off; membership revocation ends the connection", async () => {
  vi.useFakeTimers();
  const sockets: Socket[] = [];
  class Socket {
    OPEN = 1;
    readyState = this.OPEN;
    constructor(readonly url: string) {
      sockets.push(this);
    }
    onclose!: (ev: CloseEvent) => void;
    onopen!: () => void;
    onmessage!: (ev: MessageEvent) => void;
    send = vi.fn();
    close = vi.fn();
  }
  vi.stubGlobal("WebSocket", Socket);
  const revoked = vi.fn(),
    event = vi.fn();
  connectTeamWs("alpha/beta", { onEvent: event, onMembershipRevoked: revoked });
  expect(sockets[0].url).toBe("wss://pontia.dev/api/cowork/teams/alpha%2Fbeta/ws");
  sockets[0].onclose(new CloseEvent("close", { code: 1006 }));
  await vi.advanceTimersByTimeAsync(0);
  sockets[1].onclose(new CloseEvent("close", { code: 1006 }));
  await vi.advanceTimersByTimeAsync(499);
  expect(sockets).toHaveLength(2);
  await vi.advanceTimersByTimeAsync(1);
  sockets[2].onopen();
  sockets[2].onmessage(new MessageEvent("message", { data: '{"type":"team.updated"}' }));
  expect(event).toHaveBeenCalledWith({ type: "team.updated" });
  await vi.advanceTimersByTimeAsync(30000);
  expect(sockets[2].send).toHaveBeenCalledWith('{"type":"ping"}');
  sockets[2].onmessage(new MessageEvent("message", { data: '{"type":"pong"}' }));
  await vi.advanceTimersByTimeAsync(39999);
  expect(sockets[2].close).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(sockets[2].close).toHaveBeenCalledTimes(1);
  sockets[2].onclose(new CloseEvent("close", { code: 1000 }));
  await vi.advanceTimersByTimeAsync(1000);
  sockets[3].onopen();
  sockets[3].onclose(new CloseEvent("close", { code: 4003 }));
  await vi.advanceTimersByTimeAsync(60000);
  expect(revoked).toHaveBeenCalledTimes(1);
  expect(refresh).toHaveBeenCalledTimes(1);
  expect(sockets).toHaveLength(4);
  expect(sockets[2].send).toHaveBeenCalledTimes(2);
});

test("summary reads absolute counts, preserves filters on refresh and discards stopped reads", async () => {
  vi.useFakeTimers();
  const summary = createSummaryStore(new CoworkApi(cowork));
  const data = {
    teams: [{ id: "team" }],
    pending_items: [item],
    attention_items: [{ id: "mention" }],
    total_pending_count: 8,
    total_unread_attention_count: 3,
  };
  network.mockImplementation(async () => reply(data));
  summary.start();
  await vi.advanceTimersByTimeAsync(0);
  expect(summary.hasTeams).toBe(true);
  expect(summary.totalPendingCount).toBe(8);
  expect(summary.totalUnreadAttentionCount).toBe(3);
  expect(summary.pendingItems).toEqual([item]);
  expect(summary.attentionItems).toEqual([{ id: "mention" }]);
  await summary.refresh({ current_bot_id: "a/b" });
  expect(network.mock.calls.at(-1)?.[0]).toBe(
    "https://pontia.dev/api/cowork/inbox/summary?current_bot_id=a%2Fb",
  );
  network.mockResolvedValueOnce(reply({ ...data, total_pending_count: 1 }));
  await summary.refresh();
  expect(summary.totalPendingCount).toBe(1);
  await vi.advanceTimersByTimeAsync(30000);
  expect(summary.totalPendingCount).toBe(8);
  const pending = summary.refresh();
  await Promise.resolve();
  summary.stop();
  await pending;
  await vi.advanceTimersByTimeAsync(60000);
  expect(network).toHaveBeenCalledTimes(5);
  expect(summary.hasTeams).toBe(false);
  expect(summary.totalPendingCount).toBe(0);
});

test("clearing an offline default with pending proxy requests requires confirmation", async () => {
  vi.spyOn(hostContext, "useDashboardHost").mockReturnValue(host("offline"));
  vi.spyOn(coworkContext, "useCowork").mockReturnValue({
    userId: "me",
    api: new CoworkApi(cowork),
    summary: createSummaryStore(new CoworkApi(cowork)),
    deliver,
    deliverSelfTrigger,
    connectTeamWs,
    profile: vi.fn(),
  });
  const bot = {
    id: "bot",
    owner_user_id: "me",
    device_id: "device",
    local_bot_id: "local",
    name: "Helper",
  };
  network
    .mockResolvedValueOnce(reply({ members: [], bots: [bot] }))
    .mockResolvedValueOnce(reply({ bot, pending_proxy_count: 2 }))
    .mockResolvedValueOnce(reply({}));
  const onSaved = vi.fn();
  render(MyBotsDialog, {
    open: true,
    team: {
      id: "team",
      slug: "team",
      name: "Team",
      role: "member",
      member_count: 2,
      allow_permanent_invites: false,
      last_channel_id: "general",
      pending_inbox_count: 2,
    },
    onSaved,
  });
  const picker = await screen.findByRole("combobox");
  expect(screen.getByRole("checkbox")).toBeChecked();
  await fireEvent.keyDown(picker, { key: "ArrowDown" });
  const none = await screen.findByRole("option", { name: "None" });
  await userEvent.click(none);
  await waitFor(() => expect(picker).toHaveTextContent("None"));
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  const confirmation = await screen.findByRole("alertdialog");
  expect(network).toHaveBeenCalledTimes(2);
  await fireEvent.click(within(confirmation).getByRole("button", { name: "Confirm changes" }));
  await waitFor(() => expect(onSaved).toHaveBeenCalledOnce());
  expect(network.mock.calls[2]).toEqual([
    "https://pontia.dev/api/cowork/teams/team/me/default-bot",
    expect.objectContaining({ method: "PUT", body: '{"bot":null}' }),
  ]);
});

test("a disabled online target rejects delivery before verifying the request", async () => {
  const dashboard = host("online");
  dashboard.devices[0].coworkEnabled = false;
  await expect(deliver(dashboard, item, card)).rejects.toThrow();
  expect(network).not.toHaveBeenCalled();
  expect(send).not.toHaveBeenCalled();
});

test("suspension clears Cowork heartbeat and stale close cannot replace the online socket", async () => {
  vi.useFakeTimers();
  const sockets: Socket[] = [];
  class Socket {
    constructor() {
      sockets.push(this);
    }
    onopen!: () => void;
    onclose!: (event: CloseEvent) => void;
    close = vi.fn();
    send = vi.fn();
  }
  vi.stubGlobal("WebSocket", Socket);
  const ws = connectTeamWs("team", { onEvent: vi.fn() });
  try {
    sockets[0].onopen();
    document.dispatchEvent(new Event("freeze"));
    await vi.advanceTimersByTimeAsync(60000);
    expect(sockets[0].close).toHaveBeenCalledOnce();
    expect(sockets[0].send).not.toHaveBeenCalled();
    document.dispatchEvent(new Event("resume"));
    window.dispatchEvent(new Event("online"));
    expect(sockets[1].close).toHaveBeenCalledOnce();
    sockets[0].onclose(new CloseEvent("close", { code: 1006 }));
    await vi.advanceTimersByTimeAsync(30000);
    expect(sockets).toHaveLength(3);
  } finally {
    ws.close();
  }
});
