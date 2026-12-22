import { invalidateClientDependencies } from "./agentClients";
import {
  skipToken,
  type CreateQueryOptions,
  type QueryFunctionContext,
} from "@tanstack/svelte-query";
import type { AgentClientModels, AgentClientView, SessionCreationOption } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";
import { readStoredWith, scopedKey, writeStored } from "../lib/storage/webStorage";

const catalogLifetime = 15 * 60 * 1000;

export async function setDefaultModel(
  device: DeviceRuntime,
  client: AgentClientView,
  model: string,
  effort?: string | null,
) {
  const entry = await device.api.setAgentClientDefaultModel(client, model, effort);
  await updateCatalog(device, client, entry);
  invalidateClientDependencies(device);
}

type CatalogClient = Pick<AgentClientView, "client_type" | "client_key">;

async function updateCatalog(
  device: DeviceRuntime,
  { client_type, client_key }: CatalogClient,
  entry: AgentClientModels,
) {
  const queryKey = ["agent-client-models", client_type, client_key];
  await device.queryClient.cancelQueries({ queryKey });
  writeStored(
    scopedKey("pontia.modelCatalog", device.id, client_type, client_key),
    JSON.stringify(entry),
  );
  device.queryClient.setQueriesData({ queryKey }, entry);
}

export function modelCatalogRefresh(
  device: DeviceRuntime,
  { client_type, client_key }: CatalogClient,
  workspaceId?: string,
) {
  return {
    queryKey: ["refresh-agent-client-models", client_type, client_key, workspaceId],
    enabled: false,
    retry: false,
    gcTime: 0,
    queryFn: async ({ signal }: QueryFunctionContext) => {
      const entry = await device.api.listAgentClientModels(
        client_type,
        client_key,
        signal,
        workspaceId,
        false,
      );
      signal.throwIfAborted();
      await updateCatalog(device, { client_type, client_key }, entry);
      return entry;
    },
  };
}

export function modelCatalogQuery(
  device: DeviceRuntime,
  client: Pick<AgentClientView, "client_type" | "client_key" | "version">,
  workspaceId?: string,
) {
  const { client_type, client_key, version } = client;
  const storageKey = scopedKey("pontia.modelCatalog", device.id, client_type, client_key);
  const queryKey = ["agent-client-models", client_type, client_key, version];
  function read(): AgentClientModels | undefined {
    return (
      readStoredWith(storageKey, (saved) => {
        const entry = JSON.parse(saved);
        if (
          entry?.native_efforts &&
          Array.isArray(entry.models) &&
          typeof entry.fetched_at === "number"
        )
          return entry;
      }) ?? undefined
    );
  }

  function remember(entry: AgentClientModels) {
    if ((read()?.fetched_at ?? 0) <= entry.fetched_at) {
      writeStored(storageKey, JSON.stringify(entry));
    }
  }

  function fresh(entry: AgentClientModels) {
    return entry.version === version && Date.now() - entry.fetched_at < catalogLifetime;
  }

  return {
    queryKey,
    initialData: read,
    queryFn: async ({ signal }: QueryFunctionContext) => {
      const local = read();
      if (local && fresh(local)) return local;
      const preferCache = !!local || !device.queryClient.getQueryState(queryKey)?.isInvalidated;
      const saved = await device.api.listAgentClientModels(
        client_type,
        client_key,
        signal,
        workspaceId,
        preferCache,
      );
      signal.throwIfAborted();
      remember(saved);
      if (!preferCache || fresh(saved)) return saved;
      if (!local || saved.fetched_at >= local.fetched_at) {
        device.queryClient.setQueryData(queryKey, saved);
      }
      const latest = await device.api.listAgentClientModels(
        client_type,
        client_key,
        signal,
        workspaceId,
        false,
      );
      signal.throwIfAborted();
      remember(latest);
      return latest;
    },
    retry: false,
    refetchOnWindowFocus: false,
  };
}

export function creationOptionCatalog(
  device: DeviceRuntime,
  option: SessionCreationOption | undefined,
  workspaceId: string,
): CreateQueryOptions<AgentClientModels> {
  if (!option?.model_catalog_key)
    return { queryKey: ["no-creation-model-catalog"], queryFn: skipToken };
  return modelCatalogQuery(
    device,
    { ...option, client_key: option.model_catalog_key },
    workspaceId,
  );
}
