import type { DeviceRuntime } from "../../device/runtime";

export function workflowListQuery(
  device: DeviceRuntime,
  target: { kind: "bot"; id: string; topicId?: string | null } | { kind: "session"; id: string },
) {
  const topicId = target.kind === "bot" ? target.topicId : null;
  return {
    queryKey: [
      "workflows",
      device.id,
      target.kind,
      target.id,
      ...(topicId ? [topicId] : []),
    ] as const,
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      device.api.listWorkflows(
        target.kind === "bot"
          ? { botId: target.id, topicId: topicId ?? undefined }
          : { sessionId: target.id },
        signal,
      ),
  };
}

export function botWorkflowsQuery(device: DeviceRuntime, botId: string, topicId?: string | null) {
  return workflowListQuery(device, { kind: "bot", id: botId, topicId });
}
