import { translate, type MessageKey } from "$lib/i18n";
import { useDeviceRuntime } from "../../device/context";
import { onMount } from "svelte";
import { toast } from "svelte-sonner";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { ApiError } from "../../api/errors";
import type {
  AgentClientInstallMethod,
  AgentClientOperation,
  AgentClientView,
} from "../../api/types";
import { agentClientDetailCache } from "./agentClientDetailCache";
import { invalidateAgentClient } from "../../queries/agentClients";
import { followOperation, operationComplete } from "./agentClientInstall";

export type ClientStatusTone = "busy" | "error" | "inactive" | "warning" | "off" | "success";

/** One status per client: problems first, then whether it is enabled. */
export function clientStatus(
  client: AgentClientView,
  operation: AgentClientOperation | null,
): { tone: ClientStatusTone; label: MessageKey } {
  if (operation?.status === "running")
    return {
      tone: "busy",
      label: operation.cancel_requested
        ? "clients.install.status.cancelling"
        : operation.action === "setup" || operation.phase === "setting_up"
          ? "clients.settingUp"
          : operation.action === "upgrade"
            ? "clients.install.phase.upgrading"
            : "clients.install.status.installing",
    };
  if (operation?.status === "failed")
    return {
      tone: "error",
      label:
        operation.action === "setup"
          ? "clients.status.setupFailed"
          : operation.action === "upgrade"
            ? "clients.upgrade.statusFailed"
            : "clients.install.status.failed",
    };
  if (client.detection.status === "not_detected")
    return { tone: "inactive", label: "clients.detection.not_detected" };
  if (client.detection.status === "unknown")
    return { tone: "warning", label: "clients.status.detectionUnknown" };
  if (client.setup.status === "required")
    return { tone: "warning", label: "clients.status.setupRequired" };
  if (client.setup.status === "unknown")
    return { tone: "warning", label: "clients.status.setupUnknown" };
  return client.enabled
    ? { tone: "success", label: "common.enabled" }
    : { tone: "off", label: "common.disabled" };
}

export function createAgentClients(onDeepLink?: (client: AgentClientView) => void) {
  const device = useDeviceRuntime();
  const {
    listAgentClients,
    patchAgentClient,
    resetAgentClient,
    setupAgentClient,
    installAgentClient,
    upgradeAgentClient,
    checkAgentClientUpdates,
    getLatestAgentClientOperation,
    getAgentClientOperation,
    cancelAgentClientOperation,
  } = device.api;
  const profiles = device.agentProfileQueries.createAgentProfilesQuery();

  let clients = $state<AgentClientView[]>([]);
  let selectedId = $state<string | null>(null);
  let error = $state("");
  let loadFailed = $state(false);
  let refreshing = $state(false);
  let saving = $state<string[]>([]);
  let starting = $state(false);
  let disposed = false;
  let cancellingOperation = $state(false);
  let currentOperation = $state<AgentClientOperation | null>(null);
  let reconnecting = $state(false);
  let loading = $state(true);
  let streamController: AbortController | null = null;
  let settledOperationId: string | null = null;

  const groups = $derived(
    (
      [
        ["detected", clients.filter((client) => client.detection.status !== "not_detected")],
        ["not_detected", clients.filter((client) => client.detection.status === "not_detected")],
      ] as const
    ).filter(([, list]) => list.length > 0),
  );
  const ordered = $derived(groups.flatMap(([, list]) => list));
  const selected = $derived(
    ordered.find((client) => client.id === selectedId) ?? ordered[0] ?? null,
  );
  const operationBusy = $derived(
    starting || currentOperation?.status === "running" || cancellingOperation,
  );

  function operationFor(client: AgentClientView): AgentClientOperation | null {
    if (
      client.detection.status === "detected" &&
      currentOperation?.status === "failed" &&
      currentOperation.action === "install"
    )
      return null;
    return currentOperation?.client_type === client.client_type &&
      currentOperation.client_key === client.client_key
      ? currentOperation
      : null;
  }

  function profileCount(client: AgentClientView): number {
    return (profiles.data ?? []).filter(
      (profile) =>
        profile.client_type === client.client_type && profile.client_key === client.client_key,
    ).length;
  }

  function select(client: AgentClientView) {
    selectedId = client.id;
    error = "";
  }

  const detailRevision = $state<Record<string, number>>({});
  async function refreshClient(client: Pick<AgentClientView, "client_type" | "client_key">) {
    invalidateAgentClient(device, client);
    const cache = agentClientDetailCache(await device.access.uploadStorageScope(), client);
    cache.saveAuth(null);
    cache.saveQuota(null);
    const key = client.client_type + ":" + client.client_key;
    detailRevision[key] = (detailRevision[key] ?? 0) + 1;
    await load();
  }

  async function load() {
    const loaded = await listAgentClients();
    if (!clients.length) {
      const target = new URLSearchParams(window.location.search).get("client");
      const match = loaded.find(
        (client) => target === `${client.client_type}:${client.client_key}`,
      );
      if (match) {
        select(match);
        onDeepLink?.(match);
      }
    }
    clients = loaded;
    loadFailed = false;
  }

  async function loadLatestOperation() {
    const previous = currentOperation;
    let latest = await getLatestAgentClientOperation();
    if (latest && latest.output_offset > 0) latest = await loadFullOutput(latest);
    if (disposed || currentOperation !== previous) return;
    trackOperation(latest);
    if (
      latest &&
      previous?.status === "running" &&
      previous.id === latest.id &&
      operationComplete(latest)
    )
      await settleOperation();
  }

  async function loadFullOutput(operation: AgentClientOperation): Promise<AgentClientOperation> {
    let offset = 0;
    let output = "";
    let snapshot = operation;
    while (offset < operation.log_size) {
      snapshot = await getAgentClientOperation(operation.id, offset);
      if (snapshot.next_offset <= offset) break;
      output += snapshot.output;
      offset = snapshot.next_offset;
    }
    return { ...snapshot, output, output_offset: 0 };
  }

  async function refresh(checkUpdates = false) {
    refreshing = true;
    error = "";
    try {
      if (checkUpdates) await checkAgentClientUpdates();
      await Promise.all([load(), loadLatestOperation()]);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
      loadFailed = clients.length === 0;
    } finally {
      refreshing = false;
    }
  }

  async function settleOperation() {
    const completed = currentOperation;
    if (!completed || completed.status === "running") return;
    reconnecting = false;
    await refreshClient(completed);
    if (completed.action === "setup") return;
    if (completed.status === "succeeded" && settledOperationId !== completed.id) {
      settledOperationId = completed.id;
      const installed = clients.find(
        (client) =>
          client.client_type === completed.client_type &&
          client.client_key === completed.client_key,
      );
      if (completed.action === "upgrade") {
        toast.success(translate("clients.upgrade.succeeded"), { description: installed?.name });
        return;
      }
      toast.success(
        translate("clients.install.toast", { name: installed?.name ?? "Agent Client" }),
        {
          description: translate("clients.install.toastBody"),
        },
      );
    }
  }

  function trackOperation(operation: AgentClientOperation | null) {
    streamController?.abort();
    currentOperation = operation;
    reconnecting = false;
    if (!operation || operationComplete(operation)) return;
    const controller = new AbortController();
    streamController = controller;
    void followOperation(device.api, operation, controller.signal, (snapshot, disconnected) => {
      currentOperation = snapshot;
      reconnecting = disconnected;
    })
      .then(() => {
        if (!controller.signal.aborted) return settleOperation();
      })
      .catch((cause) => {
        if (!controller.signal.aborted)
          error = cause instanceof Error ? cause.message : String(cause);
      });
  }

  onMount(() => {
    let first = true;
    const unsubscribe = device.connection.sseStatus.subscribe((status) => {
      if (!first && status !== "open") return;
      first = false;
      void refresh().finally(() => {
        loading = false;
      });
    });
    return () => {
      unsubscribe();
      streamController?.abort();
      disposed = true;
    };
  });

  async function startOperation(start: () => Promise<AgentClientOperation>) {
    starting = true;
    error = "";
    try {
      const operation = await start();
      if (disposed) return;
      trackOperation(operation);
      if (operationComplete(operation)) await settleOperation();
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 409) await loadLatestOperation();
      else throw cause;
    } finally {
      starting = false;
    }
  }

  async function cancelOperation() {
    if (!currentOperation || currentOperation.status !== "running") return;
    cancellingOperation = true;
    error = "";
    try {
      const cancelled = await cancelAgentClientOperation(currentOperation.id);
      if (currentOperation?.id !== cancelled.id || currentOperation.status !== "running") return;
      currentOperation = {
        ...currentOperation,
        phase: cancelled.phase,
        status: cancelled.status,
        cancel_requested: cancelled.cancel_requested,
        error: cancelled.error,
        log_size: Math.max(currentOperation.log_size, cancelled.log_size),
      };
      if (cancelled.status !== "running") {
        trackOperation(currentOperation);
        if (operationComplete(currentOperation)) await settleOperation();
      }
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      cancellingOperation = false;
    }
  }

  async function perform(client: AgentClientView, action: () => Promise<void>) {
    saving = [...saving, client.id];
    error = "";
    try {
      await action();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      saving = saving.filter((id) => id !== client.id);
    }
  }

  function toggle(client: AgentClientView) {
    return perform(client, async () => {
      const saved = await patchAgentClient(client, { enabled: !client.enabled });
      clients = clients.map((entry) => (entry.id === saved.id ? saved : entry));
      invalidateAgentClient(device, saved);
      if (!isMobileShell())
        toast.success(
          saved.enabled ? translate("clients.enabled") : translate("clients.disabled"),
          {
            description: translate("clients.sessionsUnchanged"),
          },
        );
    });
  }

  function reset(client: AgentClientView) {
    return perform(client, async () => {
      await resetAgentClient(client);
      await refreshClient(client);
      toast.success(translate("clients.restored"));
    });
  }

  return {
    detailRevision: (client: AgentClientView) =>
      detailRevision[client.client_type + ":" + client.client_key] ?? 0,
    get clients() {
      return clients;
    },
    get groups() {
      return groups;
    },
    get selected() {
      return selected;
    },
    get error() {
      return error;
    },
    get loadFailed() {
      return loadFailed;
    },
    get refreshing() {
      return refreshing;
    },
    get activeOperation() {
      return currentOperation;
    },
    get operationBusy() {
      return operationBusy;
    },
    get cancellingOperation() {
      return cancellingOperation;
    },
    get reconnecting() {
      return reconnecting;
    },
    get loading() {
      return loading;
    },
    saving: (client: AgentClientView) => saving.includes(client.id),
    operationFor,
    profileCount,
    select,
    refresh: () => refresh(true),
    setup: (client: AgentClientView) =>
      perform(client, () => startOperation(() => setupAgentClient(client))),
    install: (client: AgentClientView, method: AgentClientInstallMethod) =>
      startOperation(() => installAgentClient(client, method.id, "setupAndEnable")),
    upgrade: (client: AgentClientView) => startOperation(() => upgradeAgentClient(client)),
    cancelOperation,
    toggle,
    reset,
  };
}
