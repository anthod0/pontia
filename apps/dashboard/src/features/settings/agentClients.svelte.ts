import { translate, type MessageKey } from "$lib/i18n";
import { useDeviceRuntime } from "../../device/context";
import { onMount } from "svelte";
import { toast } from "svelte-sonner";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { ApiError } from "../../api/errors";
import { isTransientNetworkError } from "../../api/client";
import type {
  AgentClientInstallMethod,
  AgentClientOperation,
  AgentClientOperationState,
  AgentClientSetupOperation,
  AgentClientView,
} from "../../api/types";
import { agentClientDetailCache } from "./agentClientDetailCache";
import { invalidateAgentClient } from "../../queries/agentClients";
import { readOperationStream } from "./agentClientInstall";

export type ClientStatusTone = "busy" | "error" | "inactive" | "warning" | "off" | "success";

/** One status per client: problems first, then whether it is enabled. */
export function clientStatus(
  client: AgentClientView,
  setup: AgentClientSetupOperation | null,
  install: AgentClientOperation | null,
): { tone: ClientStatusTone; label: MessageKey } {
  if (install?.status === "running")
    return {
      tone: "busy",
      label: install.cancel_requested
        ? "clients.install.status.cancelling"
        : install.phase === "setting_up"
          ? "clients.settingUp"
          : install.action === "upgrade"
            ? "clients.install.phase.upgrading"
            : "clients.install.status.installing",
    };
  if (install?.status === "failed")
    return {
      tone: "error",
      label:
        install.action === "upgrade"
          ? "clients.upgrade.statusFailed"
          : "clients.install.status.failed",
    };
  if (setup?.status === "running") return { tone: "busy", label: "clients.settingUp" };
  if (setup?.status === "failed") return { tone: "error", label: "clients.status.setupFailed" };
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
    getAgentClientSetup,
    installAgentClient,
    upgradeAgentClient,
    checkAgentClientUpdates,
    getLatestAgentClientOperation,
    getAgentClientOperation,
    cancelAgentClientOperation,
    streamAgentClientOperation,
  } = device.api;
  const profiles = device.agentProfileQueries.createAgentProfilesQuery();

  let clients = $state<AgentClientView[]>([]);
  let selectedId = $state<string | null>(null);
  let error = $state("");
  let loadFailed = $state(false);
  let refreshing = $state(false);
  let saving = $state<string[]>([]);
  let startingSetup = $state<string | null>(null);
  let startingInstall = $state<string | null>(null);
  let cancellingInstall = $state(false);
  let setupOperation = $state<AgentClientSetupOperation | null>(null);
  let installOperation = $state<AgentClientOperation | null>(null);
  let setupConnectionError = $state("");
  let installConnectionError = $state("");
  let setupLoading = $state(true);
  let installLoading = $state(true);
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
  const setupBusy = $derived(startingSetup !== null || setupOperation?.status === "running");
  const installBusy = $derived(
    startingInstall !== null || installOperation?.status === "running" || cancellingInstall,
  );
  const operationBusy = $derived(setupBusy || installBusy);

  function operationFor(client: AgentClientView): AgentClientSetupOperation | null {
    if (startingSetup === client.id && setupOperation?.status !== "running")
      return {
        id: "",
        client_type: client.client_type,
        client_key: client.client_key,
        status: "running",
        error: null,
        output: "",
      };
    return setupOperation?.client_type === client.client_type &&
      setupOperation.client_key === client.client_key
      ? setupOperation
      : null;
  }

  function installOperationFor(client: AgentClientView): AgentClientOperation | null {
    if (
      client.detection.status === "detected" &&
      installOperation?.status === "failed" &&
      installOperation.action === "install"
    )
      return null;
    return installOperation?.client_type === client.client_type &&
      installOperation.client_key === client.client_key
      ? installOperation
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

  async function loadLatestInstall() {
    const previous = installOperation;
    installOperation = await getLatestAgentClientOperation();
    installConnectionError = "";
    if (!installOperation) return;
    if (installOperation.output_offset > 0)
      installOperation = await loadFullOutput(installOperation);
    if (installOperation.status === "running") startOperationStream(installOperation);
    else if (previous?.status === "running" && previous.id === installOperation.id) {
      streamController?.abort();
      await settleOperation();
    }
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
      await Promise.all([load(), loadLatestInstall()]);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
      loadFailed = clients.length === 0;
    } finally {
      refreshing = false;
    }
  }

  function mergeInstallState(state: AgentClientOperationState, logSize: number) {
    if (!installOperation || installOperation.id !== state.id) return;
    installOperation = { ...installOperation, ...state, log_size: logSize };
  }

  async function settleOperation() {
    const completed = installOperation;
    if (!completed || completed.status === "running") return;
    installConnectionError = "";
    await refreshClient(completed);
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

  function startOperationStream(operation: AgentClientOperation) {
    streamController?.abort();
    const controller = new AbortController();
    streamController = controller;
    void (async () => {
      while (!controller.signal.aborted && installOperation?.id === operation.id) {
        try {
          const response = await streamAgentClientOperation(
            operation.id,
            installOperation.next_offset,
            controller.signal,
          );
          installConnectionError = "";
          await readOperationStream(response.body!, (event) => {
            if (controller.signal.aborted || installOperation?.id !== operation.id) return;
            if (event.event === "log") {
              if (event.offset === installOperation.next_offset) {
                installOperation = {
                  ...installOperation,
                  output: installOperation.output + event.chunk,
                  next_offset: event.next_offset,
                  log_size: Math.max(installOperation.log_size, event.next_offset),
                };
              }
              return;
            }
            mergeInstallState(event.operation, event.log_size);
          });
          if (controller.signal.aborted || installOperation?.id !== operation.id) return;
          if (installOperation.status !== "running") {
            await settleOperation();
            return;
          }
          installConnectionError = translate("clients.install.reconnecting");
        } catch (cause) {
          if (controller.signal.aborted) return;
          installConnectionError = cause instanceof Error ? cause.message : String(cause);
          try {
            const snapshot = await getAgentClientOperation(
              operation.id,
              installOperation?.next_offset ?? 0,
              { signal: controller.signal },
            );
            if (installOperation?.id !== operation.id) return;
            installOperation = {
              ...snapshot,
              output: installOperation.output + snapshot.output,
            };
            if (snapshot.status !== "running") {
              await settleOperation();
              return;
            }
          } catch {
            // The device can be temporarily unavailable while Pontia integration restarts it.
          }
        }
        await new Promise((resolve) => setTimeout(resolve, 1000));
      }
    })();
  }

  onMount(() => {
    let first = true;
    const unsubscribe = device.connection.sseStatus.subscribe((status) => {
      if (!first && status !== "open") return;
      first = false;
      void refresh().finally(() => {
        loading = false;
        installLoading = false;
      });
    });
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function pollSetup() {
      try {
        const operation = await getAgentClientSetup({ signal: controller.signal });
        if (controller.signal.aborted) return;
        const completed =
          operation &&
          operation.status !== "running" &&
          (setupOperation?.id !== operation.id || setupOperation.status === "running");
        setupOperation = operation;
        setupConnectionError = "";
        if (completed) {
          if (setupLoading) await load();
          else await refreshClient(operation);
        }
      } catch (cause) {
        if (!controller.signal.aborted)
          setupConnectionError = cause instanceof Error ? cause.message : String(cause);
      } finally {
        if (!controller.signal.aborted) {
          setupLoading = false;
          timer = setTimeout(pollSetup, 1500);
        }
      }
    }
    void pollSetup();
    return () => {
      unsubscribe();
      controller.abort();
      streamController?.abort();
      clearTimeout(timer);
    };
  });

  async function setup(client: AgentClientView) {
    startingSetup = client.id;
    error = "";
    try {
      setupOperation = await setupAgentClient(client);
      setupConnectionError = "";
      if (setupOperation.status !== "running") await refreshClient(client);
    } catch (cause) {
      if (isTransientNetworkError(cause)) setupConnectionError = String(cause);
      else error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      startingSetup = null;
    }
  }

  async function startOperation(
    client: AgentClientView,
    start: () => Promise<AgentClientOperation>,
  ) {
    startingInstall = client.id;
    error = "";
    try {
      installOperation = await start();
      installConnectionError = "";
      if (installOperation.status === "running") startOperationStream(installOperation);
      else await settleOperation();
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 409) await loadLatestInstall();
      else throw cause;
    } finally {
      startingInstall = null;
    }
  }

  async function cancelInstall() {
    if (!installOperation || installOperation.status !== "running") return;
    cancellingInstall = true;
    error = "";
    try {
      const cancelled = await cancelAgentClientOperation(installOperation.id);
      installOperation = {
        ...installOperation,
        phase: cancelled.phase,
        status: cancelled.status,
        cancel_requested: cancelled.cancel_requested,
        error: cancelled.error,
        log_size: Math.max(installOperation.log_size, cancelled.log_size),
      };
      if (installOperation.status !== "running") {
        streamController?.abort();
        await settleOperation();
      }
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      cancellingInstall = false;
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
    get setupBusy() {
      return setupBusy;
    },
    get installBusy() {
      return installBusy;
    },
    get activeInstall() {
      return installOperation;
    },
    get operationBusy() {
      return operationBusy;
    },
    get cancellingInstall() {
      return cancellingInstall;
    },
    get setupConnectionError() {
      return setupConnectionError;
    },
    get installConnectionError() {
      return installConnectionError;
    },
    get setupLoading() {
      return setupLoading;
    },
    get installLoading() {
      return installLoading;
    },
    get loading() {
      return loading;
    },
    saving: (client: AgentClientView) => saving.includes(client.id),
    operationFor,
    installOperationFor,
    profileCount,
    select,
    refresh: () => refresh(true),
    setup,
    install: (client: AgentClientView, method: AgentClientInstallMethod) =>
      startOperation(client, () => installAgentClient(client, method.id, "setupAndEnable")),
    upgrade: (client: AgentClientView) => startOperation(client, () => upgradeAgentClient(client)),
    cancelInstall,
    toggle,
    reset,
  };
}
