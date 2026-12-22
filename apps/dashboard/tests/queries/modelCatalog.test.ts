import { afterEach, expect, test, vi } from "vitest";
import { invalidateAgentClient } from "../../src/queries/agentClients";
import { modelCatalogQuery, modelCatalogRefresh } from "../../src/queries/modelCatalog";
import { DeviceRuntime } from "../../src/device/runtime";
import { testDevice } from "../deviceFixture";

const client = { client_type: "acp", client_key: "grok", version: "1" };
const entry = {
  native_efforts: {},
  version: "1",
  fetched_at: Date.now(),
  default_model: "first",
  models: [
    {
      id: "first",
      name: "First",
      description: "",
      reasoning_efforts: [{ id: "high", name: "High", description: "" }],
      default_reasoning_effort: "high",
    },
  ],
};
afterEach(() => vi.restoreAllMocks());

test("reuses the complete persistent catalog across selectors on the same device", async () => {
  const api = vi.spyOn(testDevice.api, "listAgentClientModels").mockResolvedValue(entry);
  await testDevice.queryClient.fetchQuery(modelCatalogQuery(testDevice, client));
  testDevice.queryClient.clear();
  const query = modelCatalogQuery(testDevice, client, "other-workspace");
  expect(query.initialData()).toEqual(entry);
  expect(await testDevice.queryClient.fetchQuery(query)).toEqual(entry);
  expect(api).toHaveBeenCalledTimes(1);
  const otherDevice = new DeviceRuntime("another-device", testDevice.access);
  try {
    expect(modelCatalogQuery(otherDevice, client).initialData()).toBeUndefined();
    expect(
      modelCatalogQuery(testDevice, { ...client, client_key: "other" }).initialData(),
    ).toBeUndefined();
  } finally {
    otherDevice.dispose();
  }
});

test.each(["expired", "version change"])(
  "displays %s data throughout background refresh",
  async (cause) => {
    const stale = { ...entry, fetched_at: cause === "expired" ? 1 : Date.now() };
    const selected = cause === "expired" ? client : { ...client, version: "2" };
    const latest = {
      ...entry,
      version: selected.version,
      fetched_at: Date.now(),
      default_model: null,
      models: [],
    };
    const pending = Promise.withResolvers<typeof latest>();
    const api = vi
      .spyOn(testDevice.api, "listAgentClientModels")
      .mockResolvedValueOnce(stale)
      .mockReturnValueOnce(pending.promise);
    const query = modelCatalogQuery(testDevice, selected);
    const refresh = testDevice.queryClient.fetchQuery(query);
    await vi.waitFor(() =>
      expect(testDevice.queryClient.getQueryData(query.queryKey)).toEqual(stale),
    );
    expect(query.initialData()).toEqual(stale);
    expect(api.mock.calls.map((call) => call[4])).toEqual([true, false]);
    pending.resolve(latest);
    expect(await refresh).toEqual(latest);
    expect(query.initialData()).toEqual(latest);
  },
);

test("client changes discard only that client's cached models and request fresh data", async () => {
  const api = vi.spyOn(testDevice.api, "listAgentClientModels").mockResolvedValue(entry);
  const query = modelCatalogQuery(testDevice, client);
  const other = modelCatalogQuery(testDevice, { ...client, client_key: "kiro" });
  await testDevice.queryClient.fetchQuery(query);
  await testDevice.queryClient.fetchQuery(other);
  invalidateAgentClient(testDevice, client);
  expect(query.initialData()).toBeUndefined();
  expect(other.initialData()).toEqual(entry);
  expect(testDevice.queryClient.getQueryState(other.queryKey)?.isInvalidated).toBe(false);
  await testDevice.queryClient.fetchQuery(query);
  expect(api.mock.calls.at(-1)?.[4]).toBe(false);
});

test("manual refresh bypasses fresh caches and supersedes a pending catalog request", async () => {
  const pending = Promise.withResolvers<typeof entry>();
  const latest = { ...entry, models: [], default_model: null };
  const api = vi
    .spyOn(testDevice.api, "listAgentClientModels")
    .mockResolvedValueOnce(entry)
    .mockReturnValueOnce(pending.promise)
    .mockResolvedValueOnce(latest);
  const query = modelCatalogQuery(testDevice, client);
  await testDevice.queryClient.fetchQuery(query);
  const otherVersion = modelCatalogQuery(testDevice, { ...client, version: "2" });
  const old = testDevice.queryClient.fetchQuery(otherVersion).catch(() => undefined);
  const refresh = modelCatalogRefresh(testDevice, client, "workspace");
  await testDevice.queryClient.fetchQuery(refresh);
  expect(api).toHaveBeenLastCalledWith("acp", "grok", expect.any(AbortSignal), "workspace", false);
  expect(api.mock.calls[1][2]?.aborted).toBe(true);
  pending.resolve({ ...entry, fetched_at: Date.now() + 1000 });
  await old;
  expect(query.initialData()).toEqual(latest);
  expect(testDevice.queryClient.getQueryData(query.queryKey)).toEqual(latest);
  expect(testDevice.queryClient.getQueryData(otherVersion.queryKey)).toEqual(latest);

  api.mockRejectedValueOnce(new Error("offline"));
  await expect(testDevice.queryClient.fetchQuery(refresh)).rejects.toThrow("offline");
  expect(query.initialData()).toEqual(latest);
  expect(testDevice.queryClient.getQueryData(query.queryKey)).toEqual(latest);
});
