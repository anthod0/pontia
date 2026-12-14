import { mkdir, realpath } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { type ControlInput } from "../src/control-socket.js";
import { type RuntimeConnection } from "../shared/control-socket.js";
import { createPontiaPiExtension } from "../src/index.js";
import type { TurnContext } from "../src/context.js";
import type { InternalEvent } from "../src/events.js";
import { LiveOutputPublisher, type LiveOutputPublisherLike } from "../src/live-output.js";
import { tempDir as isolatedTempDir } from "./temp-dir.js";

interface HandlerMap {
  [event: string]: (event: any, ctx: any) => Promise<any> | any;
}

function fakePi() {
  const handlers: HandlerMap = {};
  const commands: Record<string, { handler: (args: string, ctx: any) => Promise<void> | void }> =
    {};
  const sendUserMessage = vi.fn();
  let startEntry = 0;
  return {
    handlers,
    commands,
    sendUserMessage,
    pi: {
      on: vi.fn((event: string, handler: HandlerMap[string]) => {
        handlers[event] =
          event === "session_start"
            ? (sessionEvent, ctx = {}) =>
                handler(sessionEvent, {
                  mode: "tui",
                  ...ctx,
                  sessionManager: {
                    getSessionFile: () => "/tmp/pi/default-session.jsonl",
                    ...ctx.sessionManager,
                  },
                })
            : event === "agent_start"
              ? (agentEvent, ctx = {}) => {
                  const entryId = `entry_${++startEntry}`;
                  return handler(agentEvent, {
                    ...ctx,
                    sessionManager: {
                      getLeafId: () => entryId,
                      ...ctx.sessionManager,
                    },
                  });
                }
              : handler;
      }),
      registerTool: vi.fn(),
      registerCommand: vi.fn(
        (name: string, command: { handler: (args: string, ctx: any) => Promise<void> | void }) => {
          commands[name] = command;
        },
      ),
      sendUserMessage,
    },
  };
}

function persistentTuiContext<T extends Record<string, unknown>>(
  ctx: T,
): T & {
  mode: "tui";
  sessionManager: { getSessionFile(): string };
} {
  return {
    mode: "tui",
    sessionManager: { getSessionFile: () => "/tmp/pi/default-session.jsonl" },
    ...ctx,
  };
}

let defaultPontiaHome: string;

async function tempDir() {
  return isolatedTempDir("pontia-pi-index-");
}

beforeEach(async () => {
  defaultPontiaHome = await isolatedTempDir("pontia-pi-index-home-");
});

afterEach(() => {
  vi.useRealTimers();
});

function install(
  overrides: Partial<Parameters<typeof createPontiaPiExtension>[1]> & {
    request?: RuntimeConnection["request"];
    mcp?: {
      registerMcpServer: ReturnType<typeof vi.fn>;
      unregisterMcpServer: ReturnType<typeof vi.fn>;
    };
  } = {},
) {
  const { pi, handlers, commands, sendUserMessage } = fakePi();
  const reported: InternalEvent[] = [];
  let turnSequence = 0;
  const env: Record<string, string | undefined> = {
    PONTIA_HOME: defaultPontiaHome,
    ...overrides.env,
  };
  const managedRuntime =
    env.PONTIA_SESSION_ID && env.PONTIA_RUNTIME_INSTANCE_ID
      ? { sessionId: env.PONTIA_SESSION_ID, runtimeId: env.PONTIA_RUNTIME_INSTANCE_ID }
      : undefined;
  delete env.PONTIA_SESSION_ID;
  delete env.PONTIA_RUNTIME_INSTANCE_ID;
  const suppliedRequest = overrides.request;
  const request: RuntimeConnection["request"] = async (method, params) => {
    const record = params as Record<string, any>;
    if (managedRuntime && method === "session.context")
      return {
        session_context: {
          session_id: managedRuntime.sessionId,
          runtime_id: managedRuntime.runtimeId,
          client_type: "pi",
          session_state: "starting",
        },
      };
    if (managedRuntime && method === "runtime.register" && !record.binding.start_kind) {
      return {
        session_token: `pst_v1_${managedRuntime.sessionId}`,
        session: { session_id: managedRuntime.sessionId },
        runtime: { runtime_id: managedRuntime.runtimeId },
      };
    }
    if (!suppliedRequest) throw new Error(`Unexpected RPC: ${method}`);
    const result = await suppliedRequest(
      method,
      method === "runtime.register" ? record.binding : params,
    );
    return result;
  };
  const connection: RuntimeConnection = { request, registered() {}, async close() {} };
  const suppliedConnect = overrides.connectPi;
  Object.assign(pi, overrides.mcp);
  createPontiaPiExtension(pi as any, {
    makeReporter: vi.fn(() => ({
      report: vi.fn(async (_ctx: TurnContext, event: InternalEvent) => {
        reported.push(event);
        turnSequence += event.type === "turn.started" ? 1 : 0;
        return {
          accepted: true,
          eventId: `evt_server_${reported.length}`,
          turnId: event.type === "turn.started" ? `turn_server_${turnSequence}` : event.turn_id,
        };
      }),
    })),
    logDiagnostic: vi.fn(async () => undefined),
    makeLiveOutputPublisher: vi.fn((): LiveOutputPublisherLike => ({
      appendText: vi.fn(),
      appendReasoning: vi.fn(),
      appendUserInput: vi.fn(),
      appendToolCall: vi.fn(),
      toolExecution: vi.fn(),
      close: vi.fn(async () => undefined),
    })),
    ...overrides,
    connectPi: async (...args) =>
      suppliedConnect ? { ...(await suppliedConnect(...args)), request } : connection,
    env,
  });
  return { handlers, commands, sendUserMessage, reported, env };
}

async function installBound(overrides: Parameters<typeof install>[0] = {}) {
  const workspace = await realpath(defaultPontiaHome);
  const branchRequest = overrides.request;
  const extension = install({
    env: { PONTIA_SESSION_ID: "sess_1", PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1" },
    ...overrides,
    request: async (method, params) => {
      if (method === "workspaces.list")
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      if (branchRequest) return branchRequest(method, params);
      if (method === "session.get") return { session: {} };
      throw new Error(`Unexpected RPC: ${method}`);
    },
  });
  await extension.handlers.session_start(
    { reason: "startup" },
    {
      sessionManager: { getSessionId: () => "native_1", getCwd: () => workspace },
    },
  );
  extension.reported.length = 0;
  return extension;
}

describe("pontia pi extension lifecycle", () => {
  test("registers private MCP servers independently and clears registrations on fork", async () => {
    const registerMcpServer = vi.fn().mockImplementationOnce(() => {
      throw new Error("private-marker");
    });
    const unregisterMcpServer = vi.fn();
    const logDiagnostic = vi.fn(async () => undefined);
    const config = {
      type: "http",
      url: "https://example.org",
      headers: { Auth: "private-marker" },
    };
    const { handlers, reported } = await installBound({
      mcp: { registerMcpServer, unregisterMcpServer },
      logDiagnostic,
      request: async (method) => {
        if (method === "session.mcpServers")
          return { Local: { type: "stdio", command: "tool" }, "Case-Sensitive": config };
        throw new Error("unexpected");
      },
    });
    expect(registerMcpServer).toHaveBeenCalledWith("Local", { type: "stdio", command: "tool" });
    expect(registerMcpServer).toHaveBeenCalledWith("Case-Sensitive", config);
    expect(logDiagnostic).toHaveBeenCalledTimes(1);
    await handlers.session_shutdown({ reason: "fork" }, {});
    expect(unregisterMcpServer).toHaveBeenCalledWith("Case-Sensitive");
    expect(JSON.stringify([reported, logDiagnostic.mock.calls])).not.toContain("private-marker");
  });
  test("steer joins a busy run and rejects delivery after Pi becomes idle", async () => {
    let submit!: (input: ControlInput) => void;
    let idle = false;
    const { handlers, sendUserMessage, reported } = await installBound({
      connectPi: async (_home, _error, onSubmit) => {
        submit = onSubmit;
        return { request: async () => null, registered() {}, close: async () => {} };
      },
    });
    await handlers.model_select({}, { isIdle: () => idle });
    await handlers.agent_start({}, {});
    submit({
      input: "Adjust the task",
      inboxMessageId: "msg_steer",
      mode: "steer",
    });
    expect(sendUserMessage).toHaveBeenCalledExactlyOnceWith("Adjust the task", {
      deliverAs: "steer",
    });
    expect(reported.filter((event) => event.type === "turn.started")).toHaveLength(1);
    idle = true;
    expect(() => submit({ input: "Stale task", mode: "steer" })).toThrow(
      expect.objectContaining({ code: -32011 }),
    );
    expect(sendUserMessage).toHaveBeenCalledOnce();
  });

  test("custom runs do not inherit a pending user prompt", async () => {
    const { handlers, reported } = await installBound();
    await handlers.before_agent_start({ messageType: "user", prompt: "previous prompt" }, {});
    await handlers.before_agent_start(
      {
        messageType: "custom",
        message: {
          role: "custom",
          customType: "notification",
          content: "background notification",
          display: false,
          timestamp: 0,
        },
      },
      {},
    );
    await handlers.agent_start({}, {});

    const started = reported.find((event) => event.type === "turn.started")!;
    expect(started).toBeDefined();
    expect(started.data.input_summary).toBeUndefined();
    expect(started.data).not.toHaveProperty("inbox_message_id");
  });

  test("Dashboard input is rejected while the initial user run is preparing", async () => {
    let submit!: (input: ControlInput) => void;
    const workspace = await realpath(defaultPontiaHome);
    const { handlers, reported, sendUserMessage } = install({
      env: { PONTIA_SESSION_ID: "sess_1", PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1" },
      request: async (method) => {
        if (method === "workspaces.list")
          return { workspaces: [{ canonical_path: workspace, state: "active" }] };
        if (method === "session.get") return { session: {} };
        throw new Error(`Unexpected RPC: ${method}`);
      },
      connectPi: async (_home, _error, onSubmit) => {
        submit = onSubmit;
        return { request: async () => null, registered() {}, close: async () => {} };
      },
    });
    const ctx = {
      isIdle: () => false,
      sessionManager: { getSessionId: () => "native_1", getCwd: () => workspace },
    };
    await handlers.session_start({ reason: "startup" }, ctx);
    // Pi 1.2+ is already busy before before_agent_start has finished.
    const preparing = handlers.before_agent_start(
      { messageType: "user", prompt: "typed in tui" },
      ctx,
    );
    expect(() =>
      submit({ input: "from dashboard", inboxMessageId: "msg_busy", mode: "start_turn" }),
    ).toThrow(expect.objectContaining({ code: -32010 }));
    expect(sendUserMessage).not.toHaveBeenCalled();
    await preparing;
    await handlers.agent_start({}, ctx);

    const started = reported.find((event) => event.type === "turn.started")!;
    expect(started.data).toMatchObject({ input_summary: "typed in tui" });
    expect(started.data).not.toHaveProperty("inbox_message_id");
  });

  test.each(["before", "during"])(
    "socket input arriving %s agent_settled retains its Inbox identity and never labels manual input",
    async (arrival) => {
      let submit: ((input: ControlInput) => void) | undefined;
      let idle = true;
      const workspace = await realpath(await tempDir());
      const { handlers, reported, commands, sendUserMessage } = install({
        env: { PONTIA_SESSION_ID: "sess_direct", PONTIA_RUNTIME_INSTANCE_ID: "rtinst_direct" },
        request: vi.fn(async () => ({
          workspaces: [{ canonical_path: workspace, state: "active" }],
        })) as any,
        connectPi: async (_home, _onError, onSubmit) => {
          submit = onSubmit;
          return { request: async () => null, registered() {}, close: async () => {} };
        },
      });
      const ctx = {
        isIdle: () => idle,
        sessionManager: {
          getSessionId: () => "pi_direct",
          getCwd: () => workspace,
        },
      };
      await handlers.session_start({ reason: "startup" }, ctx);
      let started: Promise<void> | undefined;
      let settling = false;
      const deferred: Array<() => void> = [];
      let retry: Promise<void> | undefined;
      let releaseRetry!: () => void;
      const retryGate = new Promise<void>((resolve) => {
        releaseRetry = resolve;
      });
      sendUserMessage.mockImplementation(
        (input: string, options?: { expandPromptTemplates?: boolean }) => {
          const start = () => {
            if (options?.expandPromptTemplates && input.startsWith("/")) {
              const [name, args] = input.slice(1).split(" ");
              void commands[name].handler(args, ctx);
              return;
            }
            started = (async () => {
              await new Promise((resolve) => setTimeout(resolve, 0));
              await handlers.before_agent_start({ messageType: "user", prompt: input }, ctx);
              await handlers.agent_start({}, ctx);
            })();
          };
          if (settling) deferred.push(start);
          else start();
          if (input === "from dashboard") {
            retry = (async () => {
              await retryGate;
              await handlers.before_agent_start(
                { messageType: "user", prompt: "retry continuation" },
                ctx,
              );
              await handlers.agent_start({}, ctx);
            })();
          }
        },
      );
      submit!({ input: "from dashboard", inboxMessageId: "msg_direct", mode: "start_turn" });
      expect(reported.filter((event) => event.type === "turn.started")).toHaveLength(0);
      await started;
      const first = reported.find((event) => event.type === "turn.started")!;
      expect(first.data).toMatchObject({
        input_summary: "from dashboard",
        inbox_message_id: "msg_direct",
      });
      await handlers.agent_end({ messages: [] }, ctx);
      releaseRetry();
      await retry;
      const continuation = reported.filter((event) => event.type === "turn.started")[1];
      expect(continuation.data).toMatchObject({ input_summary: "retry continuation" });
      expect(continuation.data).not.toHaveProperty("inbox_message_id");

      idle = false;
      expect(() => submit!({ input: "too early", mode: "start_turn" })).toThrow(
        expect.objectContaining({ code: -32010 }),
      );
      await handlers.agent_end({ messages: [] }, ctx);
      if (arrival === "during") {
        idle = true;
        settling = true;
      }
      submit!({ input: "next from inbox", inboxMessageId: "msg_next", mode: "start_turn" });
      expect(() => submit!({ input: "duplicate while pending", mode: "start_turn" })).toThrow(
        expect.objectContaining({ code: -32010 }),
      );
      expect(reported.filter((event) => event.type === "turn.started")).toHaveLength(2);
      idle = true;
      settling = true;
      await handlers.agent_settled({}, ctx);
      settling = false;
      const commandsToRun = deferred.splice(0);
      for (const action of commandsToRun) action();
      await started;
      const second = reported.filter((event) => event.type === "turn.started")[2];
      expect(second.data).toMatchObject({ inbox_message_id: "msg_next" });
      await handlers.agent_end({ messages: [] }, ctx);

      for (const action of commandsToRun) action();
      await started;
      expect(reported.filter((event) => event.type === "turn.started")).toHaveLength(3);

      await handlers.before_agent_start({ messageType: "user", prompt: "typed manually" }, ctx);
      await handlers.agent_start({}, ctx);
      const manual = reported.filter((event) => event.type === "turn.started")[3];
      expect(manual.data).toMatchObject({ input_summary: "typed manually" });
      expect(manual.data).not.toHaveProperty("inbox_message_id");
      await handlers.session_shutdown({ reason: "quit" }, ctx);
      expect(() => submit!({ input: "stale", mode: "start_turn" })).toThrow("no longer current");
    },
  );

  test("pontia-edit resolves, navigates once without summarization, clears restored text, then submits replacement", async () => {
    const calls: string[] = [];
    const requestImpl = vi.fn(async (method: string, params?: any) => {
      if (method !== "branch.resolve") {
        return { workspaces: [{ canonical_path: defaultPontiaHome, state: "active" }] };
      }
      calls.push("resolve");
      expect(params).toEqual({
        replay_id: "replay_test",
        session_id: "sess_replay",
        runtime_id: "rtinst_replay",
        client_type: "pi",
      });
      return {
        branch_replay: {
          replay_id: "replay_test",
          session_id: "sess_replay",
          runtime_id: "rtinst_replay",
          client_type: "pi",
          replacement_input: "replacement prompt",
          target_entry_id: "native-user",
        },
      };
    });
    let replay: ((message: string) => void) | undefined;
    const { handlers, reported, commands, sendUserMessage } = install({
      connectPi: async (_home, _error, _submit, _models, onReplay) => {
        replay = onReplay;
        return { request: vi.fn(), registered() {}, async close() {} };
      },
      env: {
        PONTIA_SESSION_ID: "sess_replay",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_replay",
      },
      request: requestImpl as any,
    });
    const ctx = persistentTuiContext({
      isIdle: () => true,
      sessionManager: {
        getSessionFile: () => "/tmp/pi/default-session.jsonl",
        getSessionId: () => "pi_replay",
        getCwd: () => defaultPontiaHome,
      },
    });
    await handlers.session_start({ reason: "startup" }, ctx);
    let started: Promise<void> | undefined;
    let command: Promise<void> | void = undefined;
    sendUserMessage.mockImplementation(
      (input: string, options?: { expandPromptTemplates?: boolean }) => {
        if (options?.expandPromptTemplates) {
          command = commands["pontia-edit"].handler(
            input.slice("/pontia-edit ".length),
            persistentTuiContext(commandContext),
          );
          return;
        }
        calls.push("send");
        started = (async () => {
          await Promise.resolve();
          await handlers.before_agent_start({ messageType: "user", prompt: input }, ctx);
          await handlers.agent_start({}, ctx);
        })();
      },
    );
    const commandContext = {
      waitForIdle: vi.fn(async () => calls.push("idle")),
      navigateTree: vi.fn(async () => {
        calls.push("navigate");
        return { cancelled: false };
      }),
      ui: { setEditorText: vi.fn(() => calls.push("clear")) },
    };

    replay!("replay_test");
    await command;

    await started;
    expect(reported.find((event) => event.type === "turn.started")?.data).toMatchObject({
      input_summary: "replacement prompt",
    });
    expect(reported.find((event) => event.type === "turn.started")?.data).not.toHaveProperty(
      "inbox_message_id",
    );
    expect(sendUserMessage).toHaveBeenCalledWith("/pontia-edit replay_test", {
      expandPromptTemplates: true,
    });
    expect(commandContext.waitForIdle).toHaveBeenCalledOnce();
    expect(commandContext.navigateTree).toHaveBeenCalledOnce();
    expect(commandContext.navigateTree).toHaveBeenCalledWith("native-user", { summarize: false });
    expect(commandContext.ui.setEditorText).toHaveBeenCalledWith("");
    expect(sendUserMessage).toHaveBeenCalledWith("replacement prompt");
    expect(calls).toEqual(["resolve", "idle", "navigate", "clear", "send"]);
    await handlers.session_shutdown({ reason: "quit" }, ctx);
    expect(() => replay!("replay_stale")).toThrow("no longer current");
  });

  test.each([
    ["cancelled navigation", { cancelled: true }, undefined, "branch_replay_navigation_cancelled"],
    [
      "navigation failure",
      undefined,
      new Error("navigation failed"),
      "branch_replay_navigation_failed",
    ],
  ])(
    "pontia-edit diagnoses %s and never submits replacement",
    async (_name, navigationResult, navigationError, code) => {
      const logDiagnostic = vi.fn(async () => undefined);
      const { commands, sendUserMessage } = await installBound({
        env: {
          PONTIA_SESSION_ID: "sess_replay",
          PONTIA_RUNTIME_INSTANCE_ID: "rtinst_replay",
        },
        request: vi.fn(async () => ({
          branch_replay: {
            replay_id: "replay_test",
            session_id: "sess_replay",
            runtime_id: "rtinst_replay",
            client_type: "pi",
            replacement_input: "replacement prompt",
            target_entry_id: "native-user",
          },
        })) as any,
        logDiagnostic,
      });
      const navigateTree = navigationError
        ? vi.fn(async () => {
            throw navigationError;
          })
        : vi.fn(async () => navigationResult);

      await commands["pontia-edit"].handler(
        "replay_test",
        persistentTuiContext({
          waitForIdle: vi.fn(async () => undefined),
          navigateTree,
          ui: { setEditorText: vi.fn() },
        }),
      );

      expect(sendUserMessage).not.toHaveBeenCalled();
      expect(logDiagnostic).toHaveBeenCalledWith(
        expect.any(String),
        expect.objectContaining({ code }),
      );
    },
  );

  test("pontia-edit diagnoses resolution and submission failures without retrying navigation", async () => {
    const resolveDiagnostic = vi.fn(async () => undefined);
    const failedResolve = await installBound({
      env: {
        PONTIA_SESSION_ID: "sess_replay",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_replay",
      },
      request: vi.fn(async () => Promise.reject(new Error("stale runtime"))) as any,
      logDiagnostic: resolveDiagnostic,
    });
    const resolveNavigation = vi.fn();
    await failedResolve.commands["pontia-edit"].handler(
      "replay_test",
      persistentTuiContext({
        waitForIdle: vi.fn(),
        navigateTree: resolveNavigation,
        ui: { setEditorText: vi.fn() },
      }),
    );
    expect(resolveNavigation).not.toHaveBeenCalled();
    expect(failedResolve.sendUserMessage).not.toHaveBeenCalled();
    expect(resolveDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({
        code: "branch_replay_resolve_failed",
      }),
    );

    const submitDiagnostic = vi.fn(async () => undefined);
    const failedSubmit = await installBound({
      env: {
        PONTIA_SESSION_ID: "sess_replay",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_replay",
      },
      request: vi.fn(async () => ({
        branch_replay: {
          replay_id: "replay_test",
          session_id: "sess_replay",
          runtime_id: "rtinst_replay",
          client_type: "pi",
          replacement_input: "replacement prompt",
          target_entry_id: "native-user",
        },
      })) as any,
      logDiagnostic: submitDiagnostic,
    });
    failedSubmit.sendUserMessage.mockImplementation(() => {
      throw new Error("send failed");
    });
    const submitNavigation = vi.fn(async () => ({ cancelled: false }));
    await failedSubmit.commands["pontia-edit"].handler(
      "replay_test",
      persistentTuiContext({
        waitForIdle: vi.fn(async () => undefined),
        navigateTree: submitNavigation,
        ui: { setEditorText: vi.fn() },
      }),
    );
    expect(submitNavigation).toHaveBeenCalledOnce();
    expect(submitDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({
        code: "branch_replay_submission_failed",
      }),
    );
  });

  test.each(["tui", "rpc"])(
    "session_start in %s reports ready from server runtime context",
    async (mode) => {
      const workspace = await realpath(await tempDir());
      const requestImpl = vi.fn(async (method: string) => {
        expect(method).toBe("workspaces.list");
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      });
      const { handlers, reported } = install({
        env: {
          PONTIA_SESSION_ID: "sess_ready",
          PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
        },
        request: requestImpl as any,
      });

      await handlers.session_start(
        { reason: "startup" },
        {
          mode,
          sessionManager: {
            getSessionId: () => "pi_session_1",
            getSessionFile: () => "/tmp/pi/session.jsonl",
            getSessionDir: () => "/tmp/pi",
            getCwd: () => workspace,
          },
        },
      );

      expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
      expect(reported[0]).toMatchObject({
        session_id: "sess_ready",
        data: {
          runtime_id: "rtinst_1",
          client_session_key: "pi_session_1",
          client_session_file: "/tmp/pi/session.jsonl",
          client_session_dir: "/tmp/pi",
          client_cwd: workspace,
        },
      });
    },
  );

  test("external RPC in an active Workspace stays unbound on first input", async () => {
    const request = vi.fn(async (method: string) => {
      if (method === "session.context") return { session_context: null };
      return { workspaces: [{ canonical_path: defaultPontiaHome, state: "active" }] };
    });
    const { handlers, reported } = install({ request });
    const ctx = {
      mode: "rpc",
      sessionManager: {
        getSessionId: () => "external",
        getSessionFile: () => join(defaultPontiaHome, "pi.jsonl"),
        getCwd: () => defaultPontiaHome,
      },
    };
    await handlers.session_start({ reason: "startup" }, ctx);
    await handlers.before_agent_start({ messageType: "user", prompt: "hello" }, ctx);
    expect(request.mock.calls.map(([method]) => method)).toEqual(["session.context"]);
    expect(reported).toEqual([]);
  });

  test.each([
    ["print mode", "print", "/tmp/pi/session.jsonl"],
    ["json mode", "json", "/tmp/pi/session.jsonl"],
    ["rpc --no-session", "rpc", undefined],
    ["--no-session", "tui", undefined],
  ])("session_start ignores %s", async (_case, mode, sessionFile) => {
    const requestImpl = vi.fn(async () => ({
      workspaces: [{ canonical_path: "/workspace", state: "active" }],
    }));
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_ignored",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_ignored",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        mode,
        sessionManager: {
          getSessionId: () => "pi_session_ignored",
          getSessionFile: () => sessionFile,
          getSessionDir: () => "/tmp/pi",
          getCwd: () => "/workspace",
        },
      },
    );

    expect(requestImpl).not.toHaveBeenCalled();
    expect(reported).toEqual([]);
  });

  test("session_start new reports agent client ready from server runtime context", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string) => {
      expect(method).toBe("workspaces.list");
      return { workspaces: [{ canonical_path: workspace, state: "active" }] };
    });
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_new",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_new",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "new" },
      {
        sessionManager: {
          getSessionId: () => "pi_session_new",
          getSessionFile: () => "/tmp/pi/new-session.jsonl",
          getSessionDir: () => "/tmp/pi",
          getCwd: () => workspace,
        },
      },
    );

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
    expect(reported[0]).toMatchObject({
      session_id: "sess_new",
      data: {
        runtime_id: "rtinst_new",
        client_session_key: "pi_session_new",
        client_session_file: "/tmp/pi/new-session.jsonl",
        client_session_dir: "/tmp/pi",
        client_cwd: workspace,
      },
    });
  });

  test("stale inherited runtime identity does not identify a new native pi session", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string, params?: any) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return { session_context: null };
      }
      if (method === "runtime.register") {
        const body = params;
        expect(body).toMatchObject({
          client_session_key: "pi_session_fresh",
        });
        expect(body).not.toHaveProperty("session_id");
        expect(body).not.toHaveProperty("runtime_id");
        return {
          session_token: "pst_v1_sess_fresh",
          session: { session_id: "sess_fresh" },
          runtime: {
            runtime_id: "rtinst_fresh",
          },
        };
      }
      return Promise.reject(new Error(`unexpected ${method}`));
    });
    const { handlers, reported } = install({
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: {
          getSessionId: () => "pi_session_fresh",
          getSessionFile: () => "/tmp/pi/fresh.jsonl",
          getSessionDir: () => "/tmp/pi",
          getCwd: () => workspace,
        },
      },
    );

    expect(reported).toEqual([]);
    await handlers.before_agent_start({ messageType: "user", prompt: "first message" }, {});
    await handlers.agent_start(
      {},
      {
        sessionManager: { getSessionId: () => "pi_session_fresh", getCwd: () => workspace },
      },
    );
    expect(reported[0]).toMatchObject({
      session_id: "sess_fresh",
      data: { runtime_id: "rtinst_fresh", client_session_key: "pi_session_fresh" },
    });
  });

  test.each(["idle", "busy", "interrupted"])(
    "a %s pontia session for the native key suppresses duplicate TUI binding",
    async (sessionState) => {
      const workspace = await realpath(await tempDir());
      const requestImpl = vi.fn(async (method: string) => {
        if (method === "workspaces.list") {
          return { workspaces: [{ canonical_path: workspace, state: "active" }] };
        }
        if (method === "session.context") {
          return {
            session_context: {
              session_id: "sess_active",
              session_state: sessionState,
              client_type: "pi",
              client_session_key: "pi_session_active",
              runtime_id: "rtinst_active",
            },
          };
        }
        return Promise.reject(new Error(`unexpected ${method}`));
      });
      const { handlers, reported } = install({ request: requestImpl as any });

      await handlers.session_start(
        { reason: "startup" },
        {
          sessionManager: { getSessionId: () => "pi_session_active", getCwd: () => workspace },
        },
      );

      expect(reported).toEqual([]);
    },
  );

  test("a starting pontia session allows its native client to finish binding and report ready", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_starting",
            session_state: "starting",
            client_type: "pi",
            runtime_id: "rtinst_starting",
          },
        };
      }
      if (method === "runtime.register") {
        return {
          session_token: "pst_v1_sess_starting",
          session: { session_id: "sess_starting" },
          runtime: {
            runtime_id: "rtinst_bound",
          },
        };
      }
      return Promise.reject(new Error(`unexpected ${method}`));
    });
    const { handlers, reported } = install({ request: requestImpl as any });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_starting", getCwd: () => workspace },
      },
    );

    expect(requestImpl).toHaveBeenCalledWith(
      "runtime.register",
      expect.not.objectContaining({
        start_command: expect.anything(),
      }),
    );
    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
    expect(reported[0]).toMatchObject({
      session_id: "sess_starting",
      data: { runtime_id: "rtinst_bound" },
    });
  });

  test("manual session_start startup immediately reattaches when client session already has a pontia binding", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string, params?: any) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_existing",
            session_state: "exited",
            client_type: "pi",
            client_session_key: "pi_session_resumed",
            runtime_id: "rtinst_exited",
          },
        };
      }
      if (method === "runtime.register") {
        expect(params).toMatchObject({
          client_session_key: "pi_session_resumed",
          client_session_file: "/tmp/pi/resumed.jsonl",
        });
        return {
          session_token: "pst_v1_sess_existing",
          session: { session_id: "sess_existing" },
          runtime: {
            runtime_id: "rtinst_reattached",
          },
        };
      }
      return Promise.reject(new Error(`unexpected ${method}`));
    });
    const { handlers, reported } = install({
      env: {
        TMUX: "/tmp/tmux-1000/default,2071,502",
        TMUX_PANE: "%42",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: {
          getSessionId: () => "pi_session_resumed",
          getSessionFile: () => "/tmp/pi/resumed.jsonl",
          getSessionDir: () => "/tmp/pi",
          getCwd: () => workspace,
        },
      },
    );

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
    expect(reported[0]).toMatchObject({
      session_id: "sess_existing",
      data: {
        runtime_id: "rtinst_reattached",
        client_session_key: "pi_session_resumed",
        client_session_file: "/tmp/pi/resumed.jsonl",
      },
    });
  });

  test.each(["startup", "new"])(
    "manual %s injects its profile into the first prompt",
    async (reason) => {
      const workspace = await realpath(await tempDir());
      const requestImpl = vi.fn(async (method: string) => {
        if (method === "workspaces.list") {
          return { workspaces: [{ canonical_path: workspace, state: "active" }] };
        }
        if (method === "session.context") {
          return { session_context: null };
        }
        if (method === "runtime.register") {
          return {
            session_token: "pst_v1_sess_manual",
            session: { session_id: "sess_manual" },
            runtime: { runtime_id: "rtinst_manual" },
          };
        }
        if (method === "session.get") {
          return { session_instructions: { system_prompt: "first-turn-profile" } };
        }
        return Promise.reject(new Error("unexpected"));
      });
      const { handlers, reported, env } = install({
        env: {
          TMUX: "/tmp/tmux-1000/default,2071,502",
          TMUX_PANE: "%42",
        },
        request: requestImpl as any,
      });

      await handlers.session_start(
        { reason },
        {
          sessionManager: {
            getSessionId: () => "pi_session_manual",
            getSessionFile: () => "/tmp/pi/session.jsonl",
            getSessionDir: () => "/tmp/pi",
            getCwd: () => workspace,
          },
        },
      );

      expect(requestImpl).not.toHaveBeenCalledWith("runtime.register", expect.anything());
      expect(reported).toEqual([]);

      const event = {
        messageType: "user",
        prompt: "first message",
        systemPromptOptions: { sections: {} as Record<string, string> },
      };
      const promptContext = {
        sessionManager: { buildSessionProjection: () => ({ messages: [] }) },
      };
      await handlers.before_agent_start(event, promptContext);

      expect(event.systemPromptOptions.sections.pontia_session_instructions).toBe(
        "first-turn-profile",
      );
      expect(env.PONTIA_SESSION_ID).toBe("sess_manual");
      expect(env.PONTIA_RUNTIME_INSTANCE_ID).toBe("rtinst_manual");
      expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
      await handlers.agent_start(
        {},
        {
          sessionManager: {
            getSessionId: () => "pi_session_manual",
            getSessionFile: () => "/tmp/pi/session.jsonl",
            getSessionDir: () => "/tmp/pi",
            getCwd: () => workspace,
          },
        },
      );

      expect(reported.map((event) => event.type)).toEqual(["session.ready", "turn.started"]);
      expect(reported[1]).toMatchObject({
        session_id: "sess_manual",
        data: { input_summary: "first message" },
      });
      const nextEvent = { ...event, prompt: "follow-up", systemPromptOptions: { sections: {} } };
      await handlers.before_agent_start(nextEvent, promptContext);
      expect(nextEvent.systemPromptOptions.sections).toEqual({
        pontia_session_instructions: "first-turn-profile",
      });
      expect(
        requestImpl.mock.calls.filter(([method]) => method === "runtime.register"),
      ).toHaveLength(1);
    },
  );

  test("session_start skips manual binding when current workspace is not active", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [] };
      }
      return Promise.reject(new Error("unexpected"));
    });
    const logDiagnostic = vi.fn(async () => undefined);
    const { handlers, reported } = install({
      env: {},
      request: requestImpl as any,
      logDiagnostic,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_manual", getCwd: () => workspace },
      },
    );
    await handlers.before_agent_start(
      { messageType: "user", prompt: "typed in tui", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, {});

    expect(reported).toEqual([]);
    expect(logDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ code: "workspace_not_active" }),
    );
  });

  test("session_start binds a precreated Session without a registered Workspace", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string) => {
      expect(method).toBe("workspaces.list");
      return { workspaces: [] };
    });
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_ready",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_1", getCwd: () => workspace },
      },
    );

    expect(reported).toMatchObject([
      { type: "session.ready", session_id: "sess_ready", data: { runtime_id: "rtinst_1" } },
    ]);
  });

  test("session_start confirms binding without HTTP configuration", async () => {
    const root = await tempDir();
    const workspace = await realpath(await tempDir());
    await mkdir(join(root, ".pontia"), { recursive: true });

    const requestImpl = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_discovered",
            session_state: "exited",
            client_type: "pi",
            runtime_id: "rtinst_old",
          },
        };
      }
      if (method === "runtime.register") {
        return {
          session_token: "pst_v1_sess_discovered",
          session: { session_id: "sess_discovered" },
          runtime: { runtime_id: "rtinst_discovered" },
        };
      }
      return Promise.reject(new Error("unexpected"));
    });
    const { handlers, reported } = install({
      env: { PONTIA_HOME: join(root, ".pontia") },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_discovered", getCwd: () => workspace },
      },
    );

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
  });

  test("session_start uses PONTIA_HOME loaded after extension registration", async () => {
    const root = await tempDir();
    const workspace = await realpath(await tempDir());
    const stableHome = join(root, ".pontia-stable");
    await mkdir(stableHome, { recursive: true });

    const requestImpl = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return { session_context: null };
      }
      if (method === "runtime.register") {
        return {
          session_token: "pst_v1_sess_late_env",
          session: { session_id: "sess_late_env" },
          runtime: { runtime_id: "rtinst_late_env" },
        };
      }
      return Promise.reject(new Error("unexpected"));
    });
    const { handlers, reported, env } = install({
      env: { PONTIA_HOME: join(root, ".pontia") },
      request: requestImpl as any,
    });

    env.PONTIA_HOME = stableHome;
    const sessionManager = { getSessionId: () => "pi_session_late_env", getCwd: () => workspace };
    await handlers.session_start({ reason: "startup" }, { sessionManager });
    await handlers.before_agent_start(
      { messageType: "user", prompt: "first message", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, { sessionManager });

    expect(requestImpl).toHaveBeenCalledWith("session.get", { session_id: "sess_late_env" });
    expect(reported.map((event) => event.type)).toEqual(["session.ready", "turn.started"]);
    expect(reported[0]).toMatchObject({ session_id: "sess_late_env" });
  });

  test("agent_start does not report a turn from inherited identity alone", async () => {
    const dir = await tempDir();
    const requestImpl = vi.fn(async () => {
      throw new Error("unexpected request");
    });

    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_consumed",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_consumed",
        PONTIA_HOME: dir,
      },
      request: requestImpl as any,
    });

    await handlers.agent_start({}, {});

    expect(reported).toEqual([]);
    expect(requestImpl).not.toHaveBeenCalled();
  });

  test("manual tui agent_start uses the bound session and hook input", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      return {
        session_token: "pst_v1_sess_bound",
        session: { session_id: "sess_bound" },
        runtime: {
          runtime_id: "rtinst_bound",
        },
      };
    });
    const { handlers, reported } = install({
      env: {},
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_manual", getCwd: () => workspace },
      },
    );
    await handlers.before_agent_start(
      { messageType: "user", prompt: "typed in tui", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, {});

    expect(reported.map((event) => event.type)).toEqual(["session.ready", "turn.started"]);
    expect(reported[1]).toMatchObject({
      session_id: "sess_bound",
      data: { runtime_id: "rtinst_bound", input_summary: "typed in tui" },
    });
  });

  test("session_start fork binds a new pontia session with parent lineage", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string, params?: any) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      expect(method).toBe("runtime.register");
      const body = params;
      expect(body).toMatchObject({
        client_session_key: "pi_child",
        start_kind: "fork",
        parent_session_id: "sess_parent",
      });
      expect(body).not.toHaveProperty("runtime_id");
      return {
        session_token: "pst_v1_sess_child",
        session: { session_id: "sess_child" },
        runtime: {
          runtime_id: "rtinst_child",
        },
      };
    });
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_parent",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_parent",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_parent", getCwd: () => workspace },
      },
    );
    await handlers.session_start(
      { reason: "fork" },
      {
        sessionManager: { getSessionId: () => "pi_child", getCwd: () => workspace },
      },
    );
    await handlers.before_agent_start(
      { messageType: "user", prompt: "fork prompt", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, {});

    expect(reported.map((event) => event.type)).toEqual([
      "session.ready",
      "session.ready",
      "turn.started",
    ]);
    expect(reported[1]).toMatchObject({
      session_id: "sess_child",
      data: { runtime_id: "rtinst_child" },
    });
    expect(reported[2]).toMatchObject({
      session_id: "sess_child",
      data: { input_summary: "fork prompt" },
    });
  });

  test("session_start resume immediately reattaches when switched client session has a pontia binding", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async (method: string, params?: any) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_resume",
            session_state: "starting",
            client_type: "pi",
            runtime_id: "rtinst_resume",
          },
        };
      }
      if (method === "runtime.register") {
        expect(params).toMatchObject({
          client_session_key: "pi_session_resume",
          runtime_id: "rtinst_resume",
        });
        return {
          session_token: "pst_v1_sess_resume",
          session: { session_id: "sess_resume" },
          runtime: {
            runtime_id: "rtinst_resume",
          },
        };
      }
      return Promise.reject(new Error(`unexpected ${method}`));
    });
    const { handlers, reported } = install({
      env: {},
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "resume" },
      {
        sessionManager: { getSessionId: () => "pi_session_resume", getCwd: () => workspace },
      },
    );

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
    expect(reported[0]).toMatchObject({ session_id: "sess_resume" });
  });

  test("session_start does not report ready when binding confirmation is unavailable", async () => {
    const requestImpl = vi.fn(async () => Promise.reject(new Error("unexpected")));
    const { handlers, reported } = install({
      env: { PONTIA_SESSION_ID: "sess_partial" },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_partial", getCwd: () => "/workspace" },
      },
    );

    expect(requestImpl).toHaveBeenCalledTimes(1);
    expect(reported).toEqual([]);
  });

  test("session_start reload reconnects the existing runtime and reports ready", async () => {
    const workspace = await realpath(await tempDir());
    const request = vi.fn(async (method: string, params: Record<string, unknown>) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_reload",
            session_state: "idle",
            client_type: "pi",
            runtime_id: "rtinst_reload",
          },
        };
      }
      expect(method).toBe("runtime.register");
      expect(params).toMatchObject({
        client_session_key: "pi_session_reload",
        runtime_id: "rtinst_reload",
      });
      return {
        session_token: "pst_v1_sess_reload",
        session: { session_id: "sess_reload" },
        runtime: { runtime_id: "rtinst_reload" },
      };
    });
    const { handlers, reported } = install({ request });

    await handlers.session_start(
      { reason: "reload" },
      {
        sessionManager: {
          getSessionId: () => "pi_session_reload",
          getCwd: () => workspace,
        },
      },
    );

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
    expect(reported[0]).toMatchObject({
      session_id: "sess_reload",
      data: { runtime_id: "rtinst_reload" },
    });
  });

  test("session_start reload fails closed without an existing runtime binding", async () => {
    const workspace = await realpath(await tempDir());
    const request = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") return { session_context: null };
      throw new Error(`Unexpected RPC: ${method}`);
    });
    const logDiagnostic = vi.fn(async () => undefined);
    const { handlers, reported } = install({
      request,

      logDiagnostic,
    });

    const ctx = {
      sessionManager: {
        getSessionId: () => "pi_session_reload",
        getCwd: () => workspace,
      },
    };
    await handlers.session_start({ reason: "reload" }, ctx);
    await handlers.agent_start({}, ctx);

    expect(request.mock.calls.some(([method]) => method === "runtime.register")).toBe(false);
    expect(reported).toEqual([]);
    expect(logDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ code: "reload_session_context_missing" }),
    );
  });

  test("session_start reload rejects a changed runtime identity", async () => {
    const workspace = await realpath(await tempDir());
    const request = vi.fn(async (method: string) => {
      if (method === "workspaces.list") {
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      }
      if (method === "session.context") {
        return {
          session_context: {
            session_id: "sess_reload",
            session_state: "idle",
            client_type: "pi",
            runtime_id: "rtinst_reload",
          },
        };
      }
      if (method === "runtime.register") {
        return {
          session_token: "pst_v1_sess_reload",
          session: { session_id: "sess_reload" },
          runtime: { runtime_id: "rtinst_different" },
        };
      }
      throw new Error(`Unexpected RPC: ${method}`);
    });
    const logDiagnostic = vi.fn(async () => undefined);
    const { handlers, reported } = install({ request, logDiagnostic });

    const ctx = {
      sessionManager: {
        getSessionId: () => "pi_session_reload",
        getCwd: () => workspace,
      },
    };
    await handlers.session_start({ reason: "reload" }, ctx);
    await handlers.agent_start({}, ctx);

    expect(reported).toEqual([]);
    expect(logDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({
        code: "unexpected_extension_exception",
        details: "pi reload runtime binding changed identity",
      }),
    );
  });

  test("registers pi lifecycle handlers without custom tools", () => {
    const { pi } = fakePi();
    createPontiaPiExtension(pi as any, {
      env: {
        PONTIA_HOME: defaultPontiaHome,
        TMUX: "/tmp/tmux-1000/default,2071,502",
        TMUX_PANE: "%42",
      },
      makeReporter: vi.fn(),
      logDiagnostic: vi.fn(),
    });

    expect(pi.on).toHaveBeenCalledWith("session_start", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("before_agent_start", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("agent_start", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("message_update", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("message_end", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("agent_end", expect.any(Function));
    expect(pi.on).toHaveBeenCalledWith("session_shutdown", expect.any(Function));
    expect(pi.registerTool).not.toHaveBeenCalled();
  });

  test("session_shutdown quit reports session exited for managed runtime", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async () => ({
      workspaces: [{ canonical_path: workspace, state: "active" }],
    }));
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_exit",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_1", getCwd: () => workspace },
      },
    );
    await handlers.session_shutdown({ reason: "quit" }, {});

    expect(reported.map((event) => event.type)).toEqual(["session.ready", "session.exited"]);
    expect(reported[1]).toMatchObject({
      session_id: "sess_exit",
      data: { reason: "quit", runtime_id: "rtinst_1" },
    });
  });

  test.each(["new", "resume", "fork"])(
    "session_shutdown %s reports session exited for managed runtime",
    async (shutdownReason) => {
      const workspace = await realpath(await tempDir());
      const requestImpl = vi.fn(async () => ({
        workspaces: [{ canonical_path: workspace, state: "active" }],
      }));
      const { handlers, reported } = install({
        env: {
          PONTIA_SESSION_ID: "sess_exit",
          PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
        },
        request: requestImpl as any,
      });

      await handlers.session_start(
        { reason: "startup" },
        {
          sessionManager: { getSessionId: () => "pi_session_1", getCwd: () => workspace },
        },
      );
      await handlers.session_shutdown({ reason: shutdownReason }, {});

      expect(reported.map((event) => event.type)).toEqual(["session.ready", "session.exited"]);
      expect(reported[1]).toMatchObject({
        session_id: "sess_exit",
        data: { reason: shutdownReason, runtime_id: "rtinst_1" },
      });
    },
  );

  test("session_shutdown reload does not report session exited", async () => {
    const workspace = await realpath(await tempDir());
    const requestImpl = vi.fn(async () => ({
      workspaces: [{ canonical_path: workspace, state: "active" }],
    }));
    const { handlers, reported } = install({
      env: {
        PONTIA_SESSION_ID: "sess_exit",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
      },
      request: requestImpl as any,
    });

    await handlers.session_start(
      { reason: "startup" },
      {
        sessionManager: { getSessionId: () => "pi_session_1", getCwd: () => workspace },
      },
    );
    await handlers.session_shutdown({ reason: "reload" }, {});

    expect(reported.map((event) => event.type)).toEqual(["session.ready"]);
  });

  test("does not select an execution profile from inherited identity alone", async () => {
    const requestImpl = vi.fn(async (method: string) => {
      if (method === "session.get") {
        return { session_instructions: { system_prompt: "Reviewer instructions" } };
      }
      return { session_context: null };
    });
    const { handlers } = install({
      env: {
        PONTIA_SESSION_ID: "sess_1",
        PONTIA_RUNTIME_INSTANCE_ID: "rtinst_1",
      },
      request: requestImpl as any,
    });

    const event = {
      messageType: "user",
      prompt: "review",
      systemPrompt: "Base prompt",
      systemPromptOptions: { sections: {} as Record<string, string> },
    };
    const result = await handlers.before_agent_start(event, {
      sessionManager: { buildSessionProjection: () => ({ messages: [] }) },
    });

    expect(result).toBeUndefined();
    expect(event.systemPromptOptions.sections).toEqual({});
    expect(requestImpl).not.toHaveBeenCalled();
  });

  test.each(
    (["user", "custom"] as const).flatMap((messageType) =>
      ["Reviewer instructions", null, "error"].map((prompt) => ({ messageType, prompt })),
    ),
  )(
    "uses the bound session profile prompt $prompt for $messageType runs",
    async ({ messageType, prompt }) => {
      const workspace = await realpath(await tempDir());
      const request = vi.fn(async (method: string, params: object) => {
        if (method === "workspaces.list")
          return { workspaces: [{ canonical_path: workspace, state: "active" }] };
        if (method === "session.get") {
          expect(params).toEqual({ session_id: "sess_profile" });
          if (prompt === "error") throw new Error("snapshot unavailable");
          return { session_instructions: { system_prompt: prompt } };
        }
        throw new Error(`unexpected query: ${method}`);
      });
      const { handlers } = install({
        env: { PONTIA_SESSION_ID: "sess_profile", PONTIA_RUNTIME_INSTANCE_ID: "rt_profile" },
        request,
      });
      await handlers.session_start(
        { reason: "startup" },
        {
          sessionManager: { getSessionId: () => "native", getCwd: () => workspace },
        },
      );
      const event = {
        ...(messageType === "user"
          ? { messageType, prompt: "review" }
          : {
              messageType,
              message: {
                role: "custom",
                customType: "review",
                content: "review",
                display: false,
                timestamp: 0,
              },
            }),
        systemPrompt: "Base prompt",
        systemPromptOptions: { sections: {} as Record<string, string> },
      };
      expect(
        await handlers.before_agent_start(event, {
          sessionManager: { buildSessionProjection: () => ({ messages: [] }) },
        }),
      ).toBeUndefined();
      expect(event.systemPromptOptions.sections).toEqual(
        prompt && prompt !== "error" ? { pontia_session_instructions: prompt } : {},
      );
      expect(request).not.toHaveBeenCalledWith("profile.get", expect.anything());
    },
  );

  test("reports context usage when a hook event exposes valid usage", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_update(
      {
        context_usage: {
          used_tokens: 2,
          max_tokens: 8,
          usage_ratio: 0.25,
          confidence: "estimated",
        },
      },
      {},
    );

    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "session.context_usage_updated",
    ]);
    expect(reported[1]).toMatchObject({
      turn_id: "turn_server_1",
      data: {
        context_usage: {
          used_tokens: 2,
          max_tokens: 8,
          usage_ratio: 0.25,
          confidence: "estimated",
        },
      },
    });
  });

  test("reports context usage without overwriting the separately confirmed session model", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_update(
      { assistantMessageEvent: { text_delta: "hello" } },
      {
        model: { id: "gpt-5.5" },
        getContextUsage: () => ({ tokens: 6037, contextWindow: 128000, percent: 4.716 }),
      },
    );

    expect(reported[1].data).not.toHaveProperty("model");
    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "session.context_usage_updated",
    ]);
    expect(reported[1]).toMatchObject({
      data: {
        context_usage: {
          used_tokens: 6037,
          max_tokens: 128000,
          remaining_tokens: 121963,
          usage_ratio: 0.04716,
          confidence: "estimated",
        },
      },
    });
  });

  test("does not report fake context usage when hook events do not expose usage", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_update({ assistantMessageEvent: { text_delta: "hello " } }, {});
    await handlers.agent_end({ messages: [] }, {});

    expect(reported.map((event) => event.type)).not.toContain("session.context_usage_updated");
  });

  test("reports started, output, then completed for a bound session", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_update({ assistantMessageEvent: { text_delta: "hello " } }, {});
    await handlers.message_update({ assistantMessageEvent: { text_delta: "world" } }, {});
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, {});

    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "turn.output",
      "turn.completed",
    ]);
    expect(reported[0]).toMatchObject({
      report_key: expect.any(String),
      data: {
        runtime_id: "rtinst_1",
        input_summary: undefined,
        previous_leaf_id: "entry_1",
      },
    });
    expect(reported[1].data).toEqual({ runtime_id: "rtinst_1", output_summary: "hello world" });
  });

  test("does not report turn.started when Pi exposes no triggering entry id", async () => {
    const logDiagnostic = vi.fn(async () => undefined);
    const { handlers, reported } = await installBound({ logDiagnostic });

    await handlers.agent_start({}, { sessionManager: { getLeafId: () => null } });

    expect(reported).toEqual([]);
    expect(logDiagnostic).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ code: "turn_start_entry_id_missing" }),
    );
  });

  test("captures the previous and terminal Pi leaves at the lifecycle hook boundaries", async () => {
    const observations: string[] = [];
    let leafId: string | null = "entry_before_turn";
    let releaseStarted!: () => void;
    const startedReported = new Promise<void>((resolve) => {
      releaseStarted = resolve;
    });
    const report = vi.fn(async (_ctx: TurnContext, event: InternalEvent) => {
      observations.push(`report:${event.type}`);
      if (event.type === "turn.started") await startedReported;
      return { accepted: true, turnId: "turn_canonical" };
    });
    const { handlers } = await installBound({ makeReporter: vi.fn(() => ({ report })) });
    report.mockClear();
    observations.length = 0;
    const hookContext = {
      sessionManager: {
        getLeafId: () => {
          observations.push(`leaf:${leafId ?? "null"}`);
          return leafId;
        },
      },
    };

    const starting = handlers.agent_start({}, hookContext);
    await vi.waitFor(() => expect(report).toHaveBeenCalledTimes(1));
    expect(observations).toEqual(["leaf:entry_before_turn", "report:turn.started"]);
    expect(report.mock.calls[0]?.[1]).toMatchObject({
      report_key: expect.any(String),
      data: { previous_leaf_id: "entry_before_turn" },
    });
    await starting;

    leafId = "entry_after_turn";
    await handlers.agent_end(
      { messages: [{ role: "assistant", stopReason: "stop" }] },
      hookContext,
    );

    releaseStarted();
    const completed = report.mock.calls.find(([, event]) => event.type === "turn.completed")?.[1];
    expect(completed?.data).toMatchObject({
      terminal_leaf_id: "entry_after_turn",
    });
    expect(observations.indexOf("leaf:entry_after_turn")).toBeLessThan(
      observations.indexOf("report:turn.completed"),
    );
  });

  test("captures a content-free Pi context path before reporting turn.started", async () => {
    const observations: string[] = [];
    const report = vi.fn(async (_ctx: TurnContext, event: InternalEvent) => {
      observations.push(`report:${event.type}`);
      return { accepted: true, turnId: "turn_canonical" };
    });
    const { handlers } = await installBound({ makeReporter: vi.fn(() => ({ report })) });
    report.mockClear();
    observations.length = 0;
    const hookContext = {
      sessionManager: {
        getLeafId: () => "assistant_1",
        getBranch: () => {
          observations.push("branch");
          return [
            {
              type: "message",
              id: "user_1",
              parentId: null,
              timestamp: "2026-07-16T00:00:00Z",
              message: { role: "user", content: "secret prompt" },
            },
            {
              type: "compaction",
              id: "compact_1",
              parentId: "user_1",
              timestamp: "2026-07-16T00:00:01Z",
              summary: "secret summary",
              firstKeptEntryId: "user_1",
              tokensBefore: 10,
            },
            {
              type: "message",
              id: "assistant_1",
              parentId: "compact_1",
              timestamp: "2026-07-16T00:00:02Z",
              message: {
                role: "assistant",
                content: [{ type: "text", text: "secret answer" }],
                toolCalls: [{ name: "secret-tool", arguments: { token: "secret" } }],
              },
            },
          ];
        },
      },
    };

    await handlers.agent_start({}, hookContext);

    expect(observations).toEqual(["branch", "report:turn.started"]);
    expect(report.mock.calls[0]?.[1].data).toMatchObject({
      topology_context: {
        entries: [
          { id: "user_1", kind: "user_message" },
          { id: "compact_1", kind: "compaction" },
          { id: "assistant_1", kind: "assistant_message" },
        ],
      },
    });
    expect(JSON.stringify(report.mock.calls[0]?.[1].data)).not.toMatch(
      /secret prompt|secret summary|secret answer|secret-tool|token/,
    );
  });

  test("uses assistant message_end full text without TUI parsing", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_end(
      { message: { role: "assistant", content: [{ type: "text", text: "final answer" }] } },
      {},
    );
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, {});

    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "turn.output",
      "turn.completed",
    ]);
    expect(reported[1].data).toEqual({ runtime_id: "rtinst_1", output_summary: "final answer" });
  });

  test("publishes assistant deltas and only complete tool calls to the turn live stream", async () => {
    const appendText = vi.fn();
    const appendReasoning = vi.fn();
    const appendToolCall = vi.fn();
    const close = vi.fn(async () => undefined);
    const { handlers } = await installBound({
      makeLiveOutputPublisher: vi.fn(() => ({
        appendText,
        appendReasoning,
        appendUserInput: vi.fn(),
        appendToolCall,
        toolExecution: vi.fn(),
        close,
      })),
    });

    await handlers.agent_start({}, {});
    await handlers.message_update(
      { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: "hello" } },
      {},
    );
    await handlers.message_end({ message: { role: "assistant", content: "hello" } }, {});
    await handlers.message_update(
      { assistantMessageEvent: { type: "toolcall_delta", contentIndex: 0, delta: '{"path":' } },
      {},
    );
    expect(appendToolCall).not.toHaveBeenCalled();
    await handlers.message_update(
      {
        assistantMessageEvent: {
          type: "toolcall_end",
          contentIndex: 1,
          toolCall: { id: "call_1", name: "read", arguments: { path: "README.md" } },
        },
      },
      {},
    );
    await handlers.message_update(
      { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: "done" } },
      {},
    );
    await handlers.agent_end({ messages: [] }, {});

    expect(appendText.mock.calls).toEqual([["hello"], ["done"]]);
    expect(appendReasoning).not.toHaveBeenCalled();
    expect(appendToolCall).toHaveBeenCalledWith({
      callId: "call_1",
      toolName: "read",
      arguments: { path: "README.md" },
    });
    expect(close).toHaveBeenCalledOnce();
  });

  test("publishes user messages consumed after the run input at their position", async () => {
    const appendUserInput = vi.fn();
    const { handlers } = await installBound({
      makeLiveOutputPublisher: vi.fn(() => ({
        appendText: vi.fn(),
        appendReasoning: vi.fn(),
        appendUserInput,
        appendToolCall: vi.fn(),
        toolExecution: vi.fn(),
        close: vi.fn(async () => undefined),
      })),
    });

    await handlers.before_agent_start({ messageType: "user", prompt: "start" }, {});
    await handlers.agent_start({}, { sessionManager: { getLeafId: () => "leaf_1" } });
    await handlers.message_start({ message: { role: "user", content: "start" } }, {});
    await handlers.message_start({ message: { role: "assistant", content: [] } }, {});
    await handlers.message_start(
      { message: { role: "user", content: [{ type: "text", text: "change direction" }] } },
      {},
    );
    await handlers.agent_end({ messages: [] }, {});

    expect(appendUserInput.mock.calls).toEqual([["change direction"]]);
  });

  test("a continued run publishes its first consumed user message", async () => {
    const appendUserInput = vi.fn();
    const { handlers } = await installBound({
      makeLiveOutputPublisher: vi.fn(() => ({
        appendText: vi.fn(),
        appendReasoning: vi.fn(),
        appendUserInput,
        appendToolCall: vi.fn(),
        toolExecution: vi.fn(),
        close: vi.fn(async () => undefined),
      })),
    });

    await handlers.agent_start({}, { sessionManager: { getLeafId: () => "leaf_1" } });
    await handlers.message_start({ message: { role: "user", content: "queued steer" } }, {});
    await handlers.agent_end({ messages: [] }, {});

    expect(appendUserInput.mock.calls).toEqual([["queued steer"]]);
  });

  test("publishes thinking deltas as reasoning without adding them to the turn output", async () => {
    const appendText = vi.fn();
    const appendReasoning = vi.fn();
    const { handlers, reported } = await installBound({
      makeLiveOutputPublisher: vi.fn(() => ({
        appendText,
        appendReasoning,
        appendUserInput: vi.fn(),
        appendToolCall: vi.fn(),
        toolExecution: vi.fn(),
        close: vi.fn(async () => undefined),
      })),
    });

    await handlers.agent_start({}, {});
    for (const assistantMessageEvent of [
      { type: "thinking_start", contentIndex: 0 },
      { type: "thinking_delta", contentIndex: 0, delta: "Reading" },
      { type: "thinking_delta", contentIndex: 0, delta: "" },
      { type: "thinking_end", contentIndex: 0, content: "Reading" },
      { type: "text_delta", contentIndex: 1, delta: "answer" },
    ])
      await handlers.message_update({ assistantMessageEvent }, {});
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, {});

    expect(appendReasoning.mock.calls).toEqual([["Reading"]]);
    expect(appendText.mock.calls).toEqual([["answer"]]);
    expect(reported.find((event) => event.type === "turn.output")?.data).toEqual({
      runtime_id: "rtinst_1",
      output_summary: "answer",
    });
  });

  test("tool failures publish execution content without failing the Turn", async () => {
    const bodies: any[] = [];
    const { handlers, reported } = await installBound({
      makeLiveOutputPublisher: (context) =>
        new LiveOutputPublisher(context, {
          connection: {
            request: async (_method, body: any) => {
              bodies.push(body);
              return {
                accepted: true,
                resync_required: false,
                accepted_sequence: body.sequence ?? body.first_sequence + body.updates.length - 1,
              };
            },
          },
        }),
    });
    await handlers.agent_start({}, {});
    await handlers.tool_execution_start(
      {
        type: "tool_execution_start",
        toolCallId: "call",
        toolName: "bash",
        args: { command: "false" },
      },
      {},
    );
    await handlers.tool_execution_update(
      {
        type: "tool_execution_update",
        toolCallId: "call",
        partialResult: { content: [{ type: "text", text: "partial" }] },
      },
      {},
    );
    await handlers.tool_execution_end(
      {
        type: "tool_execution_end",
        toolCallId: "call",
        isError: true,
        result: { content: [{ type: "text", text: "failed" }] },
      },
      {},
    );
    expect(reported.map((event) => event.type)).toEqual(["turn.started"]);
    await handlers.message_update(
      { assistantMessageEvent: { type: "text_delta", delta: "continuing" } },
      {},
    );
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, {});
    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "turn.output",
      "turn.completed",
    ]);
    expect(bodies[0].items[0]).toMatchObject({
      status: { phase: "ended", outcome: "failed" },
      output: { text: "partial" },
      result: { error: "failed" },
    });
    expect(bodies[0].items[1].text).toBe("continuing");
  });

  test("uses a fresh backend-provided canonical turn id for each real pi agent_start", async () => {
    const { handlers, reported } = await installBound();

    await handlers.before_agent_start(
      { messageType: "user", prompt: "first from dashboard", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, {});
    await handlers.agent_end({ messages: [{ role: "assistant", content: "first answer" }] }, {});

    await handlers.before_agent_start(
      { messageType: "user", prompt: "second from tui", systemPrompt: "Base prompt" },
      {},
    );
    await handlers.agent_start({}, {});
    await handlers.agent_end({ messages: [{ role: "assistant", content: "second answer" }] }, {});

    const started = reported.filter((event) => event.type === "turn.started");
    expect(started).toHaveLength(2);
    expect(started.every((event) => event.turn_id === undefined)).toBe(true);
    expect(
      reported.filter((event) => event.type === "turn.output").map((event) => event.turn_id),
    ).toEqual(["turn_server_1", "turn_server_2"]);
    expect(reported.map((event) => event.type)).not.toContain("turn.created");
  });

  test.each(["edited prompt", "original prompt"])(
    "reports a new turn when replaying %s from the same Pi leaf after interruption",
    async (prompt) => {
      const appendText = vi.fn();
      const { handlers, reported } = await installBound({
        makeLiveOutputPublisher: () => ({
          appendText,
          appendReasoning: vi.fn(),
          appendUserInput: vi.fn(),
          appendToolCall: vi.fn(),
          toolExecution: vi.fn(),
          close: vi.fn(async () => undefined),
        }),
      });
      let leafId = "previous_answer";
      const ctx = { sessionManager: { getLeafId: () => leafId } };
      await handlers.before_agent_start({ messageType: "user", prompt: "original prompt" }, ctx);
      await handlers.agent_start({}, ctx);
      leafId = "aborted_answer";
      await handlers.agent_end(
        { messages: [{ role: "assistant", content: [], stopReason: "aborted" }] },
        ctx,
      );

      leafId = "previous_answer";
      await handlers.before_agent_start({ messageType: "user", prompt }, ctx);
      await handlers.agent_start({}, ctx);
      await handlers.message_update(
        { assistantMessageEvent: { text_delta: "replacement answer" } },
        ctx,
      );
      leafId = "replacement_answer";
      await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, ctx);

      const started = reported.filter((event) => event.type === "turn.started");
      expect(started).toHaveLength(2);
      expect(started[1].report_key).not.toBe(started[0].report_key);
      expect(started[1].data.input_summary).toBe(prompt);
      expect(started.map((event) => event.data.previous_leaf_id)).toEqual([
        "previous_answer",
        "previous_answer",
      ]);
      expect(appendText).toHaveBeenCalledWith("replacement answer");
      expect(reported.filter((event) => event.type === "turn.interrupted")).toMatchObject([
        { turn_id: "turn_server_1" },
      ]);
      expect(reported.filter((event) => event.type === "turn.completed")).toMatchObject([
        { turn_id: "turn_server_2", data: { terminal_leaf_id: "replacement_answer" } },
      ]);
    },
  );

  test("does not report completion when context is missing", async () => {
    const { handlers, reported } = install();

    await handlers.agent_start({}, {});
    await handlers.message_update({ assistantMessageEvent: { text_delta: "hello" } }, {});
    await handlers.agent_end({ messages: [] }, {});

    expect(reported).toEqual([]);
  });

  test("does not show a UI warning when missing context is an unbound manual session skip", async () => {
    const notify = vi.fn();
    const { handlers, reported } = install();

    await handlers.agent_start({}, { hasUI: true, ui: { notify } });

    expect(notify).not.toHaveBeenCalled();
    expect(reported).toEqual([]);
  });

  test("ignores duplicate agent_end for the same active turn", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.message_update({ assistantMessageEvent: { text_delta: "hello" } }, {});
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, {});
    await handlers.agent_end({ messages: [] }, {});

    expect(reported.map((event) => event.type)).toEqual([
      "turn.started",
      "turn.output",
      "turn.completed",
    ]);
  });

  test("reports turn.interrupted when Pi ends with an aborted assistant message", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.agent_end(
      {
        messages: [
          {
            role: "assistant",
            content: [],
            stopReason: "aborted",
            errorMessage: "Request was aborted",
          },
        ],
      },
      {},
    );

    expect(reported.map((event) => event.type)).toEqual(["turn.started", "turn.interrupted"]);
    expect(reported[1].data).toEqual({ runtime_id: "rtinst_1", terminal_leaf_id: null });
  });

  test("reports turn.interrupted when Pi surfaces an aborted operation as an error", async () => {
    const { handlers, reported } = await installBound();
    const abortController = new AbortController();
    abortController.abort();

    await handlers.agent_start({}, {});
    await handlers.agent_end(
      {
        messages: [
          {
            role: "assistant",
            content: [],
            stopReason: "error",
            errorMessage: "This operation was aborted",
          },
        ],
      },
      { signal: abortController.signal },
    );

    expect(reported.map((event) => event.type)).toEqual(["turn.started", "turn.interrupted"]);
    expect(reported[1].data).toEqual({ runtime_id: "rtinst_1", terminal_leaf_id: null });
  });

  test.each([
    { messages: [], code: "missing_assistant_message" },
    { messages: [{ role: "assistant", stopReason: "length" }], code: "length" },
  ])("reports turn.failed for $code", async ({ messages, code }) => {
    const { handlers, reported } = await installBound();
    await handlers.agent_start({}, {});
    await handlers.agent_end({ messages }, {});
    expect(reported.map((event) => event.type)).toEqual(["turn.started", "turn.failed"]);
    expect(reported[1].data.failure_code).toBe(code);
  });

  test("reports turn.failed when Pi ends with an errored assistant message", async () => {
    const { handlers, reported } = await installBound();

    await handlers.agent_start({}, {});
    await handlers.agent_end(
      {
        messages: [
          {
            role: "assistant",
            content: [],
            stopReason: "error",
            errorMessage: "model failed",
          },
        ],
      },
      {},
    );

    expect(reported.map((event) => event.type)).toEqual(["turn.started", "turn.failed"]);
    expect(reported[1].data).toEqual({
      runtime_id: "rtinst_1",
      failure_message: "model failed",
      failure_code: "error",
      terminal_leaf_id: null,
    });
  });
});
