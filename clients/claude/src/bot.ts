import { join } from "node:path";
import type { Options } from "@anthropic-ai/claude-agent-sdk";

export function botOptions(cwd: string, sessionId: string): Options {
  return {
    settings: join(cwd, ".claude", "settings.json"),
    settingSources: [],
    tools: ["Read", "Bash", "Write", "Edit"],
    allowedTools: ["Read", "Bash"],
    disallowedTools: ["Skill", "mcp__*", "AskUserQuestion"],
    strictMcpConfig: true,
    mcpServers: {},
    extraArgs: { "disable-slash-commands": null },
    permissionMode: "dontAsk",
    env: {
      ...process.env,
      PONTIA_SESSION_ID: sessionId,
      PONTIA_CLAUDE_BOT_ROOT: cwd,
      PONTIA_CLAUDE_NODE: process.execPath,
      PONTIA_CLAUDE_WRITE_GUARD: new URL("../shared/write-guard.js", import.meta.url).href,
    },
  };
}
