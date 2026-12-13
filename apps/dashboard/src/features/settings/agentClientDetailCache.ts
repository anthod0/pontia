import { readStoredWith, scopedKey, writeStored } from "$lib/storage";
import type { AgentClientAuthStatus, AgentClientQuota, AgentClientView } from "../../api/types";

function validTime(value: string) {
  return typeof value === "string" && Number.isFinite(Date.parse(value));
}

function validRows(rows: AgentClientQuota["windows"] | AgentClientQuota["balances"]) {
  if (!Array.isArray(rows)) return false;
  const ids = new Set<string>();
  for (const row of rows) {
    if (typeof row?.id !== "string" || ids.has(row.id) || typeof row.label !== "string")
      return false;
    ids.add(row.id);
    if (row.resets_at !== undefined && !validTime(row.resets_at)) return false;
    if (row.remaining_percent !== undefined && !Number.isFinite(row.remaining_percent))
      return false;
  }
  return true;
}

export function agentClientDetailCache(
  scope: string,
  { client_type, client_key }: Pick<AgentClientView, "client_type" | "client_key">,
) {
  const key = (name: string) => scopedKey(name, scope, client_type, client_key);
  const account = key("pontia.clientAccount");
  const quota = key("pontia.clientQuota");
  function validQuota(value: AgentClientQuota) {
    return (
      value?.client_type === client_type &&
      value.client_key === client_key &&
      ["available", "unauthenticated", "not_applicable", "unsupported"].includes(value.state) &&
      validTime(value.checked_at) &&
      (value.fetched_at === undefined || validTime(value.fetched_at)) &&
      typeof value.stale === "boolean" &&
      validRows(value.windows) &&
      validRows(value.balances) &&
      value.windows.every((w) => w.used_percent === undefined || Number.isFinite(w.used_percent)) &&
      value.balances.every(
        (b) =>
          (b.currency === undefined ||
            (typeof b.currency === "string" && /^[a-z]{3}$/i.test(b.currency))) &&
          [b.remaining, b.used, b.limit].every((n) => n === undefined || Number.isFinite(n)),
      )
    );
  }

  return {
    get auth(): AgentClientAuthStatus | undefined {
      return (
        readStoredWith(account, (raw) => {
          const value = JSON.parse(raw);
          return Array.isArray(value?.methods) && typeof value.state === "string"
            ? value
            : undefined;
        }) ?? undefined
      );
    },
    saveAuth(value: AgentClientAuthStatus | null) {
      writeStored(account, value ? JSON.stringify(value) : null);
    },
    get quota(): AgentClientQuota | undefined {
      return (
        readStoredWith(quota, (raw) => {
          const value = JSON.parse(raw);
          return validQuota(value) ? value : undefined;
        }) ?? undefined
      );
    },
    saveQuota(value: AgentClientQuota | null) {
      if (value !== null && !validQuota(value)) return;
      writeStored(quota, value ? JSON.stringify(value) : null);
    },
  };
}

export type AgentClientDetailCache = ReturnType<typeof agentClientDetailCache>;
