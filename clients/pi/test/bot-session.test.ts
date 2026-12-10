import { execFile } from "node:child_process";
import { mkdir, readFile, readdir, symlink, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { json } from "node:stream/consumers";
import { promisify } from "node:util";
import { expect, test } from "vitest";
import { tempDir } from "./temp-dir.js";

test("Pi enforces Bot write and edit calls before and after resuming a native session", async () => {
  const home = await tempDir("pi-bot-session-");
  const root = join(home, "alice");
  const config = join(home, "agent");
  const sessions = join(home, "sessions");
  await mkdir(root);
  await mkdir(config);
  await writeFile(join(root, "AGENTS.md"), "Pi Bot session instruction marker");
  await writeFile(join(home, "outside"), "original");
  await symlink(home, join(root, "link"));

  const calls = [
    ["write", { path: "nested/note", content: "created" }],
    ["write", { path: "../outside", content: "forbidden" }],
    ["bash", { command: "printf allowed > ../bash-marker" }],
    undefined,
    ["edit", { path: "nested/note", edits: [{ oldText: "created", newText: "edited" }] }],
    ["edit", { path: "link/outside", edits: [{ oldText: "original", newText: "forbidden" }] }],
    undefined,
  ] as const;
  let next = 0;
  const observedTools: string[][] = [];
  const instructions: string[] = [];
  const server = createServer(async (request, response) => {
    const body = (await json(request)) as {
      tools: { function: { name: string } }[];
      messages: { role: string; content: unknown }[];
    };
    observedTools.push(body.tools.map((tool) => tool.function.name).sort());
    instructions.push(
      JSON.stringify(
        body.messages.filter(
          (message) => message.role === "system" || message.role === "developer",
        ),
      ),
    );
    const call = calls[next++];
    const selected = call && {
      index: 0,
      id: `call_${next}`,
      type: "function",
      function: { name: call[0], arguments: JSON.stringify(call[1]) },
    };
    const delta = selected
      ? { role: "assistant", tool_calls: [selected] }
      : { role: "assistant", content: "done" };
    const chunk = {
      id: "completion",
      object: "chat.completion.chunk",
      model: "local",
      choices: [{ index: 0, delta, finish_reason: selected ? "tool_calls" : "stop" }],
    };
    response.writeHead(200, { "Content-Type": "text/event-stream" });
    response.end(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`);
  });
  await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("missing local model port");
    await writeFile(
      join(config, "models.json"),
      JSON.stringify({
        providers: {
          fixture: {
            baseUrl: `http://127.0.0.1:${address.port}/v1`,
            api: "openai-completions",
            apiKey: "fixture",
            models: [{ id: "local" }],
          },
        },
      }),
    );
    const cli = fileURLToPath(new URL("../node_modules/.bin/pi", import.meta.url));
    const extension = fileURLToPath(new URL("../src/index.ts", import.meta.url));
    const run = (selector: string[], extensions = ["-e", extension]) => {
      const result = promisify(execFile)(
        process.execPath,
        [
          cli,
          "--offline",
          "--approve",
          "--no-extensions",
          ...extensions,
          "--tools",
          "read,bash,write,edit",
          "--no-mcp",
          "--no-skills",
          "--pontia-bot-write-root",
          root,
          "--model",
          "fixture/local",
          "--session-dir",
          sessions,
          ...selector,
          "-p",
          "Run the requested tools.",
        ],
        {
          cwd: root,
          env: { PATH: process.env.PATH, HOME: home, PI_CODING_AGENT_DIR: config },
          timeout: 15000,
        },
      );
      result.child.stdin?.end();
      return result;
    };
    await expect(run([], [])).rejects.toThrow(/Unknown option.*--pontia-bot-write-root/);
    await run(["--session-id", "d78deaaa-677f-437c-bcb8-8c845c9927c4"]);
    expect(await readFile(join(root, "nested/note"), "utf8")).toBe("created");
    expect(await readFile(join(home, "outside"), "utf8")).toBe("original");
    expect(await readFile(join(home, "bash-marker"), "utf8")).toBe("allowed");
    const [file] = await readdir(sessions);
    await run(["--session", join(sessions, file)]);
    expect(await readFile(join(root, "nested/note"), "utf8")).toBe("edited");
    expect(await readFile(join(home, "outside"), "utf8")).toBe("original");
    const transcript = await readFile(join(sessions, file), "utf8");
    expect(
      transcript.match(/Bot file tools can only write within the bound Session directory/g),
    ).toHaveLength(2);
    expect(next).toBe(calls.length);
    for (const tools of observedTools) expect(tools).toEqual(["bash", "edit", "read", "write"]);
    for (const prompt of instructions)
      expect(prompt).toContain("Pi Bot session instruction marker");
  } finally {
    server.closeAllConnections();
    await new Promise<void>((done) => server.close(() => done()));
  }
}, 35000);
