import { readStored, scopedKey, writeStored } from "$lib/storage";
import { expect, test } from "vitest";
import { agentClientDetailCache } from "../src/features/settings/agentClientDetailCache";

test("account and quota snapshots belong to one connection, client type and client key", () => {
  const client = { client_type: "codex", client_key: "default" };
  const cache = agentClientDetailCache("device", client);
  const auth = {
    state: "authenticated" as const,
    checked_at: "2026-12-06T12:00:00Z",
    methods: [],
    supports_logout: true,
  };
  const quota = {
    ...client,
    state: "available" as const,
    windows: [],
    balances: [],
    checked_at: auth.checked_at,
    stale: false,
  };
  cache.saveAuth(auth);
  cache.saveQuota(quota);
  for (const other of [
    agentClientDetailCache("other-device", client),
    agentClientDetailCache("device", { ...client, client_type: "claude-agent" }),
    agentClientDetailCache("device", { ...client, client_key: "other" }),
  ]) {
    expect(other.auth).toBeUndefined();
    expect(other.quota).toBeUndefined();
  }
  const reopened = agentClientDetailCache("device", client);
  expect(reopened.auth).toEqual(auth);
  expect(reopened.quota).toEqual(quota);
});

test("corrupt quota snapshots are ignored and transient errors preserve the last good value", () => {
  const client = { client_type: "codex", client_key: "default" };
  const key = scopedKey("pontia.clientQuota", "device", client.client_type, client.client_key);
  const cache = agentClientDetailCache("device", client);
  const quota = {
    ...client,
    state: "available" as const,
    windows: [],
    balances: [],
    checked_at: "2026-12-06T12:00:00Z",
    stale: false,
  };
  const row = { id: "weekly", label: "Weekly" };
  for (const raw of [
    "{",
    "null",
    JSON.stringify({ ...quota, client_key: "other" }),
    JSON.stringify({ ...quota, fetched_at: "invalid" }),
    JSON.stringify({ ...quota, windows: [null] }),
    JSON.stringify({ ...quota, windows: [row, row] }),
    JSON.stringify({ ...quota, balances: [{ ...row, currency: "invalid" }] }),
  ]) {
    writeStored(key, raw);
    expect(cache.quota).toBeUndefined();
  }
  cache.saveQuota(quota);
  cache.saveQuota({ ...quota, state: "rate_limited" });
  cache.saveQuota({ ...quota, state: "unavailable" });
  expect(cache.quota).toEqual(quota);
  cache.saveQuota(null);
  expect(readStored(key)).toBeNull();
});
