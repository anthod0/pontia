import { afterEach, expect, test, vi } from "vitest";
import { LiveOutputPublisher } from "../src/live-output.js";
import { MAX_RPC_FRAME_BYTES, RpcError } from "../shared/control-socket.js";

afterEach(() => vi.useRealTimers());
function setup() {
  vi.useFakeTimers();
  const bodies: any[] = [];
  let disconnected = false;
  const publisher = new LiveOutputPublisher(
    { sessionId: "s", turnId: "t", runtimeId: "r", clientType: "pi" },
    {
      connection: {
        request: async (_method, body: any) => {
          bodies.push(body);
          if (disconnected) throw new RpcError(-32603, "offline");
          return {
            accepted: true,
            resync_required: false,
            accepted_sequence: body.sequence ?? body.first_sequence + body.updates.length - 1,
          };
        },
      },
    },
  );
  return {
    publisher,
    bodies,
    disconnect: () => {
      disconnected = true;
    },
    reconnect: () => {
      disconnected = false;
    },
  };
}
function start(id: string) {
  return { type: "tool_execution_start", toolCallId: id, toolName: "bash", args: { command: id } };
}
function update(id: string, text: string) {
  return {
    type: "tool_execution_update",
    toolCallId: id,
    partialResult: { content: [{ type: "text", text }] },
  };
}
function end(id: string, isError: boolean, text: string) {
  return {
    type: "tool_execution_end",
    toolCallId: id,
    isError,
    result: { content: [{ type: "text", text }] },
  };
}

test("snapshots keep same-name parallel calls, cumulative output and final errors separate", async () => {
  const { publisher, bodies } = setup();
  publisher.appendToolCall({ callId: "one", toolName: "bash", arguments: { command: "one" } });
  await vi.advanceTimersByTimeAsync(75);
  expect(bodies[0].items[0].status).toBeUndefined();
  publisher.toolExecution(start("one"));
  publisher.toolExecution(start("two"));
  publisher.toolExecution(update("one", "a"));
  publisher.toolExecution(update("two", "error"));
  publisher.toolExecution(update("one", "ab"));
  publisher.toolExecution(end("one", false, "ab"));
  publisher.toolExecution(end("two", true, "error"));
  publisher.toolExecution(start("one"));
  await vi.advanceTimersByTimeAsync(75);
  const updates = bodies.slice(1).flatMap((body) => body.updates);
  expect(updates.filter((u: any) => u.type === "tool_call").map((u: any) => u.call_id)).toEqual([
    "two",
  ]);
  expect(
    updates
      .filter((u: any) => u.type === "tool_output_updated")
      .map((u: any) => [u.call_id, u.text]),
  ).toEqual([
    ["one", "a"],
    ["two", "error"],
    ["one", "ab"],
  ]);
  expect(
    updates.filter((u: any) => u.type === "tool_status_updated").map((u: any) => u.status),
  ).toEqual([
    { phase: "running" },
    { phase: "running" },
    { phase: "ended", outcome: "succeeded" },
    { phase: "ended", outcome: "failed" },
  ]);
  expect(
    updates.find((u: any) => u.type === "tool_result" && u.call_id === "two").result.error,
  ).toBe("error");
  await publisher.close();
});

test("reconnect snapshots restore terminal facts and replace truncated cumulative output", async () => {
  const { publisher, bodies, disconnect, reconnect } = setup();
  publisher.toolExecution(start("one"));
  await vi.advanceTimersByTimeAsync(75);
  disconnect();
  publisher.toolExecution(update("one", "a"));
  await vi.advanceTimersByTimeAsync(75);
  publisher.toolExecution({
    ...update("one", "ab"),
    partialResult: {
      content: [{ type: "text", text: "ab" }],
      details: { truncation: { truncated: true } },
    },
  });
  publisher.toolExecution({
    ...end("one", false, "ab"),
    result: {
      content: [{ text: "ab" }, { type: "image", data: "ignored" }, { text: "done" }],
      details: { truncated: true },
    },
  });
  reconnect();
  await vi.advanceTimersByTimeAsync(500);
  const snapshot = bodies.at(-1);
  expect(snapshot.type).toBe("snapshot");
  expect(snapshot.items).toHaveLength(1);
  expect(snapshot.items[0]).toMatchObject({
    output: { text: "ab", truncated: true },
    status: { phase: "ended", outcome: "succeeded" },
    result: { content: "ab\ndone", truncated: true },
  });
  await publisher.close();
});

test("JSON escaping cannot disable later results and assistant text", async () => {
  const { publisher, bodies } = setup();
  publisher.toolExecution(start("one"));
  publisher.toolExecution(update("one", "\u0000".repeat(400_000)));
  await vi.advanceTimersByTimeAsync(75);
  expect(bodies[1].items[0].output.truncated).toBe(true);
  expect(Buffer.byteLength(JSON.stringify(bodies[1]))).toBeLessThan(MAX_RPC_FRAME_BYTES);
  publisher.toolExecution(end("one", true, "native failure"));
  publisher.appendText("continued after failure");
  await vi.advanceTimersByTimeAsync(75);
  expect(bodies[2].updates).toContainEqual(
    expect.objectContaining({
      type: "tool_status_updated",
      status: { phase: "ended", outcome: "failed" },
    }),
  );
  expect(bodies.at(-1).updates).toContainEqual(
    expect.objectContaining({ type: "assistant_text_delta", delta: "continued after failure" }),
  );
  await publisher.close();
});

test("combined snapshot accounts for the RPC envelope and tool metadata", async () => {
  const { publisher, bodies } = setup();
  for (let index = 0; index < 20; index++) {
    publisher.appendToolCall({
      callId: String(index),
      toolName: "bash",
      arguments: { command: String(index) },
    });
  }
  publisher.appendText("t".repeat(1024 * 1024));
  publisher.toolExecution(update("0", "x".repeat(1024 * 1024)));
  await vi.advanceTimersByTimeAsync(75);
  const body = bodies[0];
  expect(
    Buffer.byteLength(
      JSON.stringify({
        jsonrpc: "2.0",
        id: `pi:${Number.MAX_SAFE_INTEGER}`,
        method: "liveOutput.publish",
        params: body,
      }),
    ),
  ).toBeLessThanOrEqual(MAX_RPC_FRAME_BYTES);
  expect(body.items[0].output.truncated).toBe(true);
  expect(body.items.at(-1).text).toHaveLength(1024 * 1024);
  await publisher.close();
});

test("does not invent a call from an uncorrelated completion or infer success from missing isError", async () => {
  const { publisher, bodies } = setup();
  publisher.toolExecution(end("missing", false, "ignored"));
  publisher.appendToolCall({ callId: "one", toolName: "custom", arguments: {} });
  publisher.toolExecution({ type: "tool_execution_end", toolCallId: "one", result: null });
  await vi.advanceTimersByTimeAsync(75);
  expect(bodies[0].items).toHaveLength(1);
  expect(bodies[0].items[0]).toMatchObject({
    status: { phase: "ended" },
    result: { content: null },
  });
  await publisher.close();
});

test("bounds disconnected pending updates and oversized UTF-8 content while retaining execution status", async () => {
  const { publisher, bodies, disconnect, reconnect } = setup();
  publisher.toolExecution(start("one"));
  disconnect();
  await vi.advanceTimersByTimeAsync(75);
  for (let i = 0; i < 300; i++) publisher.toolExecution(update("one", String(i)));
  publisher.toolExecution(update("one", "界".repeat(1024 * 1024)));
  publisher.toolExecution(end("one", true, "failed"));
  reconnect();
  await vi.advanceTimersByTimeAsync(500);
  const snapshot = bodies.at(-1);
  expect(snapshot.type).toBe("snapshot");
  const item = snapshot.items[0];
  expect(Buffer.byteLength(item.output.text)).toBeLessThan(1024 * 1024);
  expect(item.output.truncated).toBe(true);
  expect(item.status).toEqual({ phase: "ended", outcome: "failed" });
  expect(item.result.truncated).toBe(true);
  await publisher.close();
});

test("tool boundaries bypass batching and an in-flight start is followed at 0ms", async () => {
  const { publisher, bodies } = setup();
  publisher.appendReasoning("think");
  publisher.toolExecution(start("one"));
  expect(bodies[0].items[1].status).toEqual({ phase: "running" });
  publisher.toolExecution(end("one", false, "done"));
  expect(bodies).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(0);
  expect(bodies[1].updates).toMatchObject([
    { type: "tool_result", result: { content: "done" } },
    { type: "tool_status_updated", status: { phase: "ended" } },
  ]);
  publisher.appendText("after");
  publisher.appendReasoning("more");
  await vi.advanceTimersByTimeAsync(74);
  expect(bodies).toHaveLength(2);
  await vi.advanceTimersByTimeAsync(1);
  expect(bodies).toHaveLength(3);
  publisher.toolExecution(start("two"));
  await vi.advanceTimersByTimeAsync(0);
  publisher.toolExecution(end("two", true, "error"));
  expect(bodies[4].updates).toHaveLength(2);
  await publisher.close();
});
