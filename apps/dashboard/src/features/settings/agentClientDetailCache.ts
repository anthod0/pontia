import { readStoredWith, scopedKey, writeStored } from "$lib/storage";
import type { AgentClientAuthStatus, AgentClientQuota, AgentClientView } from "../../api/types";

export function agentClientDetailCache(
  scope: string,
  { client_type, client_key }: Pick<AgentClientView, "client_type" | "client_key">,
) {
  const key = (name: string) => scopedKey(name, scope, client_type, client_key);
  const account = key("pontia.clientAccount");
  const quota = key("pontia.clientQuota");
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
    saveAuth(value: AgentClientAuthStatus) {
      writeStored(account, JSON.stringify(value));
    },
    get quota(): AgentClientQuota | undefined {
      return (
        readStoredWith(quota, (raw) => {
          const value = JSON.parse(raw);
          return ["available", "unauthenticated", "not_applicable", "unsupported"].includes(
            value?.state,
          ) &&
            Array.isArray(value.windows) &&
            Array.isArray(value.balances)
            ? value
            : undefined;
        }) ?? undefined
      );
    },
    saveQuota(value: AgentClientQuota | null) {
      writeStored(quota, value ? JSON.stringify(value) : null);
    },
  };
}

export type AgentClientDetailCache = ReturnType<typeof agentClientDetailCache>;
