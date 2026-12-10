import { homedir } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { checkWriteTarget } from "../shared/write-guard.js";

const rootFlag = "pontia-bot-write-root";

// Pi's write and edit tools normalize the spelling and resolve '..' before opening the file.
function resolvePiTarget(raw: string, cwd: string): string {
  let path = raw.replace(/[\u00a0\u2000-\u200a\u202f\u205f\u3000]/g, " ").replace(/^@/, "");
  if (!path) return "";
  if (path === "~") path = homedir();
  else if (path.startsWith("~/")) path = join(homedir(), path.slice(2));
  else if (path.startsWith("file://")) path = fileURLToPath(path);
  return resolve(cwd, path);
}

export function registerBotWriteGuard(pi: ExtensionAPI): void {
  pi.registerFlag(rootFlag, {
    type: "string",
    description: "Session directory for Bot file tools",
  });
  pi.on("tool_call", (event, ctx) => {
    const root = pi.getFlag(rootFlag);
    if (root === undefined || event.toolName === "read" || event.toolName === "bash") return;
    if (
      typeof root === "string" &&
      isAbsolute(root) &&
      isAbsolute(ctx.cwd) &&
      (event.toolName === "write" || event.toolName === "edit") &&
      typeof event.input?.path === "string" &&
      checkWriteTarget(root, ctx.cwd, event.input.path, {
        normalizePath: (path) => resolvePiTarget(path, ctx.cwd),
      }).ok
    )
      return;
    return {
      block: true,
      reason: "Bot file tools can only write within the bound Session directory.",
    };
  });
}
