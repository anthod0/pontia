import { realpath } from "node:fs/promises";
import { dirname, join } from "node:path";
import { expect, test, vi } from "vitest";
import { createPontiaPiExtension } from "../src/index.js";
import type { LifecycleControl } from "../src/control-socket.js";
import type { InternalEvent } from "../src/events.js";
import { tempDir } from "./temp-dir.js";

test.each(["tui", "rpc"])(
  "session switches in %s register a fresh connection and failed registration never reports ready",
  async (mode) => {
    const root = await tempDir("pc-");
    const workspace = await realpath(root);
    const handlers: Record<string, (event: any, context?: any) => Promise<void>> = {};
    const events: InternalEvent[] = [];
    const registered: string[] = [];
    const controls: LifecycleControl[] = [];
    const calls: string[] = [];
    const closes: Array<ReturnType<typeof vi.fn>> = [];
    let idle = false;
    createPontiaPiExtension(
      {
        on(name: string, handler: any) {
          handlers[name] = handler;
        },
        registerCommand() {},
      } as any,
      {
        env: { PONTIA_HOME: root },
        connectPi: async (_home, _error, _submit, _models, _replay, lifecycle) => {
          controls.push(lifecycle!);
          expect(() => lifecycle!.interrupt()).toThrow();
          expect(() => lifecycle!.shutdown()).toThrow();
          const close = vi.fn(async () => {});
          closes.push(close);
          return {
            close,
            registered(identity) {
              registered.push(identity.sessionId);
            },
            async request(method, params) {
              if (method === "event.report") {
                expect(close).not.toHaveBeenCalled();
                events.push((params as any).event);
                return { accepted: true };
              }
              if (method === "workspaces.list")
                return { workspaces: [{ canonical_path: workspace, state: "active" }] };
              if (method === "session.context") {
                const id = (params as any).client_session_key;
                return {
                  session_context: {
                    session_id: `sess_${id}`,
                    runtime_id: `rt_${id}`,
                    client_type: "pi",
                    session_state: "starting",
                  },
                };
              }
              const id = (params as any).binding.client_session_key;
              if (id === "failed") throw new Error("Registration rejected");
              return {
                session_token: `pst_v1_sess_${id}`,
                session: { session_id: `sess_${id}` },
                runtime: { runtime_id: `rt_${id}` },
              };
            },
          };
        },

        logDiagnostic: vi.fn(async () => {}),
      },
    );
    const context = (id: string) => ({
      abort: () => calls.push(`${id}:abort`),
      shutdown: () => calls.push(`${id}:shutdown`),
      mode,
      isIdle: () => idle,
      hasPendingMessages: () => false,
      sessionManager: {
        getSessionId: () => id,
        getSessionFile: () => join(root, `${id}.jsonl`),
        getCwd: () => workspace,
      },
    });
    await handlers.session_start({ reason: "startup" }, context("one"));
    expect(controls[0].shutdownIfIdle()).toBe(false);
    controls[0].interrupt();
    idle = true;
    expect(() => controls[0].interrupt()).toThrow(expect.objectContaining({ code: -32011 }));
    idle = false;
    controls[0].shutdown();
    expect(calls).toEqual(["one:abort", "one:abort", "one:shutdown"]);
    expect(events.map((event) => event.type)).toEqual(["session.ready"]);
    await handlers.session_shutdown({ reason: "new" });
    await vi.waitFor(() => expect(closes[0]).toHaveBeenCalledOnce());
    await handlers.session_start({ reason: "new" }, context("two"));
    expect(() => controls[0].interrupt()).toThrow();
    expect(() => controls[0].shutdown()).toThrow();
    controls[1].shutdown();
    expect(calls.slice(3)).toEqual(["two:abort", "two:shutdown"]);
    await handlers.session_shutdown({ reason: "new" });
    await handlers.session_start({ reason: "new" }, context("failed"));
    expect(() => controls[2].shutdown()).toThrow();
    expect(registered).toEqual(["sess_one", "sess_two"]);
    expect(events.map((event) => event.type)).toEqual([
      "session.ready",
      "session.exited",
      "session.ready",
      "session.exited",
    ]);
    await handlers.session_shutdown({ reason: "quit" });
  },
);

test("a disconnected deferred registration can initialize on the next manual turn", async () => {
  const { mkdir, rmdir } = await import("node:fs/promises");
  const { createServer } = await import("node:net");
  const { controlSocketPath } = await import("../shared/control-socket.js");
  const root = await tempDir("pd-");
  const workspace = await realpath(root);
  await mkdir(dirname(controlSocketPath(root)), { recursive: true });
  let registrations = 0;
  const sockets = new Set<import("node:net").Socket>();
  const server = createServer((socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    socket.on("error", () => {});
    let buffered = "";
    socket.on("data", (chunk) => {
      buffered += chunk.toString();
      for (;;) {
        const newline = buffered.indexOf("\n");
        if (newline < 0) break;
        const request = JSON.parse(buffered.slice(0, newline));
        buffered = buffered.slice(newline + 1);
        let result: unknown = { session_context: null };
        if (request.method === "workspaces.list")
          result = { workspaces: [{ canonical_path: workspace, state: "active" }] };
        if (request.method === "runtime.register") {
          registrations += 1;
          if (registrations === 1) {
            socket.destroy();
            return;
          }
          result = {
            session_token: "pst_v1_sess_recovered",
            session: { session_id: "sess_recovered" },
            runtime: { runtime_id: "rt_recovered" },
          };
        }
        if (request.method === "session.get") {
          result = { session_instructions: { system_prompt: "recovered-profile" } };
        }
        socket.write(`${JSON.stringify({ jsonrpc: "2.0", id: request.id, result })}\n`);
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(controlSocketPath(root), resolve));
  const handlers: Record<string, (event: any, context?: any) => Promise<void>> = {};
  const events: InternalEvent[] = [];
  createPontiaPiExtension(
    {
      on(name: string, handler: any) {
        handlers[name] = handler;
      },
      registerCommand() {},
    } as any,
    {
      env: { PONTIA_HOME: root },

      makeReporter: () => ({
        report: async (_context, event) => {
          events.push(event);
          return { accepted: true, turnId: "turn_recovered" };
        },
      }),
      logDiagnostic: vi.fn(async () => {}),
    },
  );
  const context = {
    mode: "tui",
    sessionManager: {
      getSessionId: () => "native",
      getSessionFile: () => join(root, "pi.jsonl"),
      getCwd: () => workspace,
      getLeafId: () => "entry_1",
      buildSessionProjection: () => ({ messages: [] }),
    },
  };
  try {
    await handlers.session_start({ reason: "startup" }, context);
    await handlers.before_agent_start({ messageType: "user", prompt: "first attempt" }, context);
    await handlers.agent_start({}, context);
    expect(registrations).toBe(1);
    expect(events).toEqual([]);
    const retry = {
      messageType: "user",
      prompt: "retry",
      systemPromptOptions: { sections: {} as Record<string, string> },
    };
    await handlers.before_agent_start(retry, context);
    expect(retry.systemPromptOptions.sections.pontia_session_instructions).toBe(
      "recovered-profile",
    );
    await handlers.agent_start({}, context);
    expect(registrations).toBe(2);
    expect(events.map((event) => event.type)).toEqual(["session.ready", "turn.started"]);
    expect(events[1].session_id).toBe("sess_recovered");
  } finally {
    await handlers.session_shutdown({ reason: "quit" });
    for (const socket of sockets) socket.destroy();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    await rmdir(dirname(controlSocketPath(root)));
  }
});

test("the default extension streams over its registered connection and closes the canonical turn stream", async () => {
  const root = await tempDir("pl-");
  const workspace = await realpath(root);
  const handlers: Record<string, (event: any, context?: any) => Promise<void>> = {};
  const calls: Array<{ method: string; params: any }> = [];
  const connect = vi.fn(async () => ({
    registered() {},
    async close() {},
    async request(method: string, params: object) {
      calls.push({ method, params });
      if (method === "workspaces.list")
        return { workspaces: [{ canonical_path: workspace, state: "active" }] };
      if (method === "session.context")
        return {
          session_context: {
            session_id: "sess_live",
            runtime_id: "rt_live",
            client_type: "pi",
            session_state: "starting",
          },
        };
      if (method === "runtime.register")
        return {
          session_token: "pst_v1_sess_live",
          session: { session_id: "sess_live" },
          runtime: { runtime_id: "rt_live" },
        };
      if (method === "liveOutput.publish")
        return {
          accepted: true,
          accepted_sequence: (params as any).sequence,
          resync_required: false,
        };
      expect(method).toBe("event.report");
      return { accepted: true, turn_id: "turn_canonical" };
    },
  }));
  createPontiaPiExtension(
    {
      on(name: string, handler: any) {
        handlers[name] = handler;
      },
      registerCommand() {},
    } as any,
    {
      env: { PONTIA_HOME: root },
      connectPi: connect,
    },
  );
  const context = {
    mode: "tui",
    sessionManager: {
      getSessionId: () => "native",
      getSessionFile: () => join(root, "pi.jsonl"),
      getCwd: () => workspace,
      getLeafId: () => "entry_1",
    },
  };
  try {
    await handlers.session_start({ reason: "startup" }, context);
    await handlers.agent_start({}, context);
    await handlers.message_update(
      { assistantMessageEvent: { type: "text_delta", delta: "hello" } },
      context,
    );
    await vi.waitFor(() =>
      expect(calls.filter((call) => call.method === "liveOutput.publish")).toHaveLength(1),
    );
    await handlers.agent_end({ messages: [{ role: "assistant", stopReason: "stop" }] }, context);
    await vi.waitFor(() =>
      expect(calls.some((call) => call.params.type === "stream_closed")).toBe(true),
    );
    const liveCalls = calls.filter((call) => call.method === "liveOutput.publish");
    expect(liveCalls.map((call) => call.params)).toEqual([
      expect.objectContaining({
        session_id: "sess_live",
        runtime_id: "rt_live",
        turn_id: "turn_canonical",
        type: "snapshot",
        sequence: 1,
        items: [{ kind: "assistant_text", item_id: "text_1", text: "hello" }],
      }),
      expect.objectContaining({ type: "stream_closed", sequence: 2 }),
    ]);
    expect(calls.indexOf(liveCalls[0])).toBeLessThan(
      calls.findIndex((call) => call.params.event?.type === "turn.completed"),
    );
    expect(connect).toHaveBeenCalledOnce();
  } finally {
    await handlers.session_shutdown({ reason: "quit" }, context);
  }
});
