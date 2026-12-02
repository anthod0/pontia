import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { cowork } from "../../src/modes/public/cowork/client";
import { deliver } from "../../src/modes/public/cowork/deliveryBridge";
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
const host = (state: string) =>
  ({
    devices: [{ id: "device", state, runtime: { api: { sendBotMessage: send } } }],
  }) as unknown as DashboardHost;
beforeEach(() => {
  vi.resetAllMocks();
  vi.stubGlobal("fetch", network);
  Object.defineProperty(navigator, "locks", {
    configurable: true,
    value: { request: (_: string, run: () => Promise<void>) => run() },
  });
});
afterEach(() => vi.unstubAllGlobals());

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
test("receipt retry after E2E acceptance reuses the exact receipt even offline", async () => {
  network
    .mockResolvedValueOnce(
      reply({
        content: "reviewed prompt",
        target_device_id: "device",
        target_local_bot_id: "local",
      }),
    )
    .mockResolvedValueOnce(reply({ error: "unavailable" }, 503))
    .mockResolvedValueOnce(reply({ status: "delivered" }));
  send.mockResolvedValue({ id: "local-msg", status: "normal" });
  await expect(deliver(host("online"), item, card)).rejects.toMatchObject({ status: 503 });
  await deliver(host("offline"), item, card);
  expect(send.mock.calls).toEqual([["local", "reviewed prompt"]]);
  const [, first, retry] = network.mock.calls;
  expect(first).toEqual(retry);
  expect(first[0]).toMatch(/\/receipt$/);
  expect(JSON.parse(String(first[1]?.body))).toEqual({
    target_team_bot_id: "bot",
    expected_message_version: 3,
    delivered_prompt_text: "reviewed prompt",
    local_bot_message_id: "local-msg",
  });
});
