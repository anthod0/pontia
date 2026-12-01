import type { DeviceRuntime } from "../../device/runtime";

export function workflowListQuery(
  device: DeviceRuntime,
  target: { kind: "bot" | "session"; id: string },
) {
  return {
    queryKey: ["workflows", device.id, target.kind, target.id] as const,
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      device.api.listWorkflows(
        target.kind === "bot" ? { botId: target.id } : { sessionId: target.id },
        signal,
      ),
  };
}

export function botWorkflowsQuery(device: DeviceRuntime, botId: string) {
  return workflowListQuery(device, { kind: "bot", id: botId });
}
