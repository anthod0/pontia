import { readFileSync } from "node:fs";
import { isAbsolute, resolve } from "node:path";

const { checkWriteTarget } = await import(process.env.PONTIA_CLAUDE_WRITE_GUARD);
const root = process.env.PONTIA_CLAUDE_BOT_ROOT;
const { cwd, tool_name, tool_input } = JSON.parse(readFileSync(0, "utf8"));
const target = tool_name === "NotebookEdit" ? tool_input?.notebook_path : tool_input?.file_path;

// Check both component traversal and the spelling after Claude normalizes dot segments.
const allowed =
  typeof cwd === "string" &&
  isAbsolute(cwd) &&
  typeof target === "string" &&
  target.length > 0 &&
  !target.startsWith("~") &&
  checkWriteTarget(root, cwd, target).ok &&
  checkWriteTarget(root, cwd, resolve(cwd, target)).ok;

console.log(
  JSON.stringify({
    hookSpecificOutput: {
      hookEventName: "PreToolUse",
      permissionDecision: allowed ? "allow" : "deny",
      ...(!allowed && {
        permissionDecisionReason: "File target must resolve inside this Bot directory.",
      }),
    },
  }),
);
