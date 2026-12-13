import type { AgentClientView } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";
import { scopedKey, writeStored } from "../lib/storage/webStorage";

type ClientKey = Pick<AgentClientView, "client_type" | "client_key">;

export function invalidateClientDependencies(device: DeviceRuntime) {
  for (const queryKey of [
    ["agent-clients"],
    ["bot-clients"],
    [device.id, "session-creation-options"],
    device.agentProfileQueries.agentProfileKeys.all,
  ])
    void device.queryClient.invalidateQueries({ queryKey });
}

export function invalidateAgentClient(
  device: DeviceRuntime,
  { client_type, client_key }: ClientKey,
) {
  invalidateClientDependencies(device);
  writeStored(scopedKey("pontia.modelCatalog", device.id, client_type, client_key), null);
  const queryKey = ["agent-client-models", client_type, client_key];
  void device.queryClient.cancelQueries({ queryKey });
  void device.queryClient.invalidateQueries({ queryKey });
}
