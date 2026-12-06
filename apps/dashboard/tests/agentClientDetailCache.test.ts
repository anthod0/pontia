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
