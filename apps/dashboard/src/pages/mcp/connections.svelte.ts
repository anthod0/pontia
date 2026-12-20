import { devicePreset, loopbackPreset } from "./catalog";
import { ApiError } from "../../api/errors";
import { useDashboardHost } from "../../device/hostContext";
import { oauthChannel, startLogin } from "./oauth";

import { createQuery } from "@tanstack/svelte-query";
import { translate } from "$lib/i18n";
import { useDeviceRuntime } from "../../device/context";
import type {
  McpServerInput,
  McpServerView,
  McpDeviceLogin,
  McpNotifyTarget,
} from "../../api/types";

export function useMcpConnections({
  origin,
  saved,
}: {
  origin?: () => McpNotifyTarget;
  saved?: (keepOpen: boolean) => void;
}) {
  const device = useDeviceRuntime();
  const host = useDashboardHost();
  const servers = createQuery(
    () => ({
      queryKey: ["mcp-servers", device.id],
      queryFn: ({ signal }) => device.api.listMcpServers(signal),
    }),
    () => device.queryClient,
  );
  const rows = $derived(servers.data?.mcp_servers ?? []);
  let busy = $state(false);
  let error = $state("");
  async function mutate(request: () => Promise<unknown>, keepOpen = false) {
    if (busy) return;
    busy = true;
    error = "";
    try {
      await request();
      saved?.(keepOpen);
      await servers.refetch();
    } catch (e) {
      if (e instanceof ApiError && e.code === "mcp_changed") {
        await servers.refetch();
        error = translate("mcp.changed");
        return;
      }
      error =
        e instanceof ApiError && e.code === "mcp_scope_conflict"
          ? translate("mcp.conflict")
          : e instanceof Error
            ? e.message
            : String(e);
    } finally {
      busy = false;
    }
  }
  $effect(() => {
    if (typeof BroadcastChannel === "undefined") return;
    const channel = new BroadcastChannel(oauthChannel);
    channel.onmessage = ({ data }) => {
      if (data === device.id) void servers.refetch();
    };
    return () => channel.close();
  });

  let deviceLogin = $state.raw<McpDeviceLogin & { id: string; name: string }>();
  let pasteLogin = $state.raw<Awaited<ReturnType<typeof startLogin>>>();
  async function authorize(
    server: McpServerView | McpServerInput,
    target: string | (() => Promise<string>),
    loopback = !server.preset_id || loopbackPreset(server),
  ) {
    const notifyTarget = origin?.();
    const preset = server.preset_id ? devicePreset(server) : undefined;
    if (!preset) {
      pasteLogin = await startLogin(
        host,
        device,
        target,
        notifyTarget,
        loopback,
        notifyTarget && "updated_at" in server ? server.updated_at : undefined,
      );
      return;
    }
    const id = typeof target === "string" ? target : await target();
    deviceLogin = {
      id,
      name: preset.title,
      ...(await device.api.startMcpDeviceLogin(id, notifyTarget)),
    };
  }
  async function saveSecret(input: McpServerInput) {
    await mutate(() => device.api.createMcpServer({ ...input, notify_target: origin?.() }));
    const message = error;
    error = "";
    return message;
  }
  function connect(target: McpServerInput | string, loopback?: boolean) {
    if (typeof target === "string") {
      const server = rows.find((row) => row.id === target);
      if (server) void mutate(() => authorize(server, target, loopback));
      return;
    }
    if (target.auth_mode === "none")
      return void mutate(() =>
        device.api.createMcpServer({ ...target, notify_target: origin?.() }),
      );
    void mutate(() =>
      authorize(target, async () => {
        const { mcp_server } = await device.api.createMcpServer(target);
        void servers.refetch();
        return mcp_server.id;
      }),
    );
  }
  $effect(() => {
    let initial = true;
    return device.connection.openEpoch.subscribe((epoch) => {
      if (!initial && epoch !== null) void servers.refetch();
      initial = false;
    });
  });
  return {
    servers,
    mutate,
    authorize,
    connect,
    saveSecret,
    get rows() {
      return rows;
    },
    get busy() {
      return busy;
    },
    get error() {
      return error;
    },
    clearError() {
      error = "";
    },
    get pasteLogin() {
      return pasteLogin;
    },
    get deviceLogin() {
      return deviceLogin;
    },
    dismiss() {
      deviceLogin = undefined;
      pasteLogin = undefined;
      void servers.refetch();
    },
  };
}
