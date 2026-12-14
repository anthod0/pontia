import type { Options } from "@anthropic-ai/claude-agent-sdk";
import { ReportQueue } from "../shared/report-queue.js";
import { randomUUID } from "node:crypto";
import {
  connectRuntime,
  RpcError,
  CONTROL_VERSION,
  type RuntimeConnection,
} from "../shared/control-socket.js";
import { Host, ControlError, type QueryFactory, type SessionMode } from "./host.js";
import { hostObservation, type HostEvent } from "./facts.js";

export interface Bootstrap {
  session_id: string;
  runtime_id: string;
  pontia_home: string;
  cwd: string;
  model?: string;
  reasoning_effort?: string;
  resume?: string;
  native_session_id?: string;
  system_prompt?: string;
  mcp_servers?: Options["mcpServers"];
  mode: SessionMode;
}

type ObjectValue = Record<string, unknown>;
function object(value: unknown): ObjectValue {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new ControlError("rejected", "invalid_request");
  return value as ObjectValue;
}
function string(value: unknown): string {
  if (typeof value !== "string" || !value) throw new ControlError("rejected", "invalid_request");
  return value;
}

export function bootstrap(value: unknown): Bootstrap {
  const data = object(value);
  const launch = object(data.launch);
  if (
    launch.mode !== "default" &&
    launch.mode !== "yolo" &&
    launch.mode !== "restricted" &&
    launch.mode !== "bot"
  )
    throw new ControlError("rejected", "invalid_session_mode");
  const result: Bootstrap = {
    session_id: string(data.session_id),
    runtime_id: string(data.runtime_id),
    pontia_home: string(data.pontia_home),
    cwd: string(launch.cwd),
    mode: launch.mode,
  };
  if (data.mcp_servers !== undefined)
    result.mcp_servers = object(data.mcp_servers) as Bootstrap["mcp_servers"];
  if (data.system_prompt !== undefined) result.system_prompt = string(data.system_prompt);
  if (data.model !== undefined) result.model = string(data.model);
  if (data.reasoning_effort !== undefined) result.reasoning_effort = string(data.reasoning_effort);
  if (data.resume !== undefined) result.resume = string(data.resume);
  if (data.native_session_id !== undefined)
    result.native_session_id = string(data.native_session_id);
  return result;
}

export async function serve(config: Bootstrap, factory?: QueryFactory) {
  const generation = randomUUID();
  let connected = false;
  let generationOfConnection = 0;
  let sequence = 0;
  let connection: RuntimeConnection;
  const reports = new Set<Promise<unknown>>();
  const identity = {
    sessionId: config.session_id,
    runtimeId: config.runtime_id,
    clientSessionKey: undefined as string | undefined,
  };
  const queue = new ReportQueue();
  type Observation = ReturnType<typeof hostObservation>;
  const acknowledged = new Map<string, Observation>();
  let pendingReady: { report_key: string; native_session_id: string } | undefined;
  let submitted: { id: string; metadata: ObjectValue } | undefined;

  function deliver(params: Observation) {
    const event = params.event;
    const report = queue
      .enqueue(async () => {
        const receipt = object(await connection.request("host.event", params));
        if (receipt.accepted !== true)
          throw new RpcError(-32602, "Invalid Claude fact acknowledgement");
        if (event.kind === "ready") pendingReady = undefined;
        if (event.kind === "interaction_requested" && host.hasInteraction(event.interaction_key)) {
          if (receipt.ended === true) host.cancelInteraction(event.interaction_key);
          else acknowledged.set(event.interaction_key, params);
        }
      })
      .catch((error) => {
        console.error("Claude host fact discarded", params.report_key, String(error));
        if (event.kind === "interaction_requested") host.cancelInteraction(event.interaction_key);
      });
    reports.add(report);
    void report.finally(() => reports.delete(report));
  }

  const host = new Host(
    config,
    (event: HostEvent) => {
      const params = hostObservation(generation, ++sequence, event);
      if (event.kind === "started" && submitted?.id === event.input_id) {
        Object.assign(params.event, { input: submitted.metadata });
        submitted = undefined;
      }
      if (event.kind === "ready") {
        identity.clientSessionKey = event.native_session_id;
        pendingReady = {
          report_key: params.report_key!,
          native_session_id: event.native_session_id,
        };
      }
      if (event.kind === "interaction_settled") acknowledged.delete(event.interaction_key);
      if (params.report_key || event.kind === "closed" || event.kind === "unavailable") {
        deliver(params);
      } else if (connected) {
        const current = generationOfConnection;
        void queue
          .drained()
          .then(() => {
            if (connected && current === generationOfConnection)
              return connection.request("host.event", params);
          })
          .catch(() => {});
      }
    },
    factory,
  );
  const invoke = async (request: ObjectValue): Promise<ObjectValue> => {
    try {
      switch (request.method) {
        case "input": {
          const input = { id: string(request.input_id), metadata: object(request.input) };
          host.submit(input.id, string(request.text));
          submitted = input;
          break;
        }
        case "steer":
          host.steer(string(request.input_id), string(request.text));
          break;
        case "compact":
          host.compact(string(request.operation_id));
          break;
        case "set_reasoning_effort":
          await host.setReasoningEffort(string(request.reasoning_effort));
          break;
        case "fork":
          return {
            status: "accepted",
            ...(await host.fork(
              string(request.target_message_id),
              (request.message_ids as unknown[]).map(string),
            )),
          };
        case "interrupt":
          await host.interrupt();
          break;
        case "interaction":
          if ((request.option === undefined) === (request.custom_text === undefined))
            throw new ControlError("rejected", "invalid_request");
          host.resolveInteraction(
            string(request.interaction_key),
            request.custom_text === undefined
              ? string(request.option)
              : { custom_text: string(request.custom_text) },
          );
          break;
        case "is_idle":
          return { status: "accepted", idle: host.isIdle() };
        case "close":
          await host.close();
          break;
        default:
          throw new ControlError("unsupported", "unsupported_method");
      }
      return { status: "accepted" };
    } catch (error) {
      return error instanceof ControlError
        ? { status: error.code, reason: error.reason }
        : { status: "unknown", reason: "operation_unconfirmed" };
    }
  };

  connection = await connectRuntime(
    config.pontia_home,
    () => console.error("Claude host control connection unavailable"),
    (method, params, respond, error) => {
      if (method === "host.status") {
        respond({
          result: {
            host_id: generation,
            ...host.status(),
            pending_ready: pendingReady,
            launch: {
              cwd: config.cwd,
              config_dir: process.env.CLAUDE_CONFIG_DIR,
              model: config.model,
              resume: config.resume,
            },
          },
        });
        return;
      }
      if (method !== "host.command") {
        error(-32601, "Unknown host method");
        return;
      }
      connected = true;
      host.controlRestored();
      void invoke(params)
        .then(async (result) => {
          if (params.method === "close" && result.status === "accepted") {
            await Promise.allSettled(reports);
            respond({ result }, () => {
              void connection.close();
            });
          } else respond({ result });
        })
        .catch(() => error(-32603, "Host control failed"));
    },
    async () => {
      connected = true;
      host.controlRestored();
      for (const params of acknowledged.values()) deliver(params);
    },
    () => {
      connected = false;
      generationOfConnection++;
      host.controlLost();
    },
    true,
  );
  try {
    const attached = (await connection.request("runtime.attach", {
      version: CONTROL_VERSION,
      session_id: config.session_id,
      runtime_id: config.runtime_id,
      client_session_key: identity.clientSessionKey,
    })) as Record<string, unknown>;
    if (attached.session_id !== config.session_id || attached.runtime_id !== config.runtime_id)
      throw new Error("runtime_identity_mismatch");
    connection.registered(identity);
    connected = true;
    host.controlRestored();
  } catch (error) {
    await connection.close();
    throw error;
  }
  const terminate = () => {
    void close();
  };
  process.once("SIGTERM", terminate);
  async function close() {
    process.off("SIGTERM", terminate);
    try {
      await host.close();
    } finally {
      await Promise.allSettled(reports);
      await connection.close();
    }
  }
  return { close };
}
