import type { DeviceRuntime } from "../../device/runtime";
import type {
  AgentClientInstallMethod,
  AgentClientOperation,
  AgentClientOperationState,
  AgentClientView,
} from "../../api/types";
import { readSseFrames } from "../../services/readSse";

export type OperationStreamEvent =
  | { event: "state" | "done"; operation: AgentClientOperationState; log_size: number }
  | { event: "log"; offset: number; next_offset: number; chunk: string };

export function preferredInstallMethod(client: AgentClientView): AgentClientInstallMethod | null {
  const methods = client.install?.methods ?? [];
  return methods.find((method) => method.recommended) ?? methods[0] ?? null;
}

export function missingRequired(method: AgentClientInstallMethod) {
  return method.prerequisites.filter(
    (prerequisite) => prerequisite.required && !prerequisite.satisfied,
  );
}

export function optionalWarnings(method: AgentClientInstallMethod) {
  return method.prerequisites.filter(
    (prerequisite) => !prerequisite.required && !prerequisite.satisfied,
  );
}

export function lastOutputLine(output: string): string {
  return (
    output
      .split(/[\r\n]+/)
      .map((line) => line.trim())
      .filter(Boolean)
      .at(-1) ?? ""
  );
}

export async function readOperationStream(
  body: ReadableStream<Uint8Array>,
  onEvent: (event: OperationStreamEvent) => void,
): Promise<void> {
  return readSseFrames(body, ({ event, data }) => {
    if (!["state", "log", "done"].includes(event)) return;
    onEvent({ event, ...JSON.parse(data) } as OperationStreamEvent);
  });
}

export function operationComplete(operation: AgentClientOperation) {
  return operation.status !== "running" && operation.next_offset >= operation.log_size;
}

export async function followOperation(
  api: Pick<DeviceRuntime["api"], "streamAgentClientOperation" | "getAgentClientOperation">,
  initial: AgentClientOperation,
  signal: AbortSignal,
  update: (operation: AgentClientOperation, reconnecting: boolean) => void,
): Promise<AgentClientOperation> {
  let current = initial;
  const { id } = initial;
  while (!operationComplete(current)) {
    signal.throwIfAborted();
    try {
      const response = await api.streamAgentClientOperation(id, current.next_offset, signal);
      signal.throwIfAborted();
      update(current, false);
      await readOperationStream(response.body!, (event) => {
        if (signal.aborted) return;
        if (event.event === "log") {
          if (event.offset !== current.next_offset) return;
          current = {
            ...current,
            output: current.output + event.chunk,
            next_offset: event.next_offset,
            log_size: Math.max(current.log_size, event.next_offset),
          };
        } else {
          current = { ...current, ...event.operation, log_size: event.log_size };
        }
        update(current, false);
      });
    } catch {
      signal.throwIfAborted();
      update(current, true);
      try {
        const snapshot = await api.getAgentClientOperation(id, current.next_offset, { signal });
        signal.throwIfAborted();
        current = {
          ...snapshot,
          output_offset: current.output_offset,
          output: current.output + snapshot.output,
        };
        update(current, false);
      } catch {
        // Setup may restart the device service.
      }
    }
    signal.throwIfAborted();
    if (operationComplete(current)) break;
    update(current, true);
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  return current;
}
