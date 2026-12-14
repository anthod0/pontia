import { bootstrap, serve } from "./server.js";
import { historyInfo, readHistory } from "./history.js";
import { listModels } from "./models.js";
import { preflight } from "./preflight.js";
import { usage } from "./usage.js";

async function main(): Promise<void> {
  if (process.argv[2] === "preflight") {
    await preflight();
    return;
  }
  if (process.argv[2] === "usage") {
    process.stdout.write(JSON.stringify(await usage(process.cwd())) + "\n");
    return;
  }
  if (process.argv[2] === "models") {
    process.stdout.write(JSON.stringify(await listModels(process.cwd())) + "\n");
    return;
  }
  let input = Buffer.alloc(0);
  // The parent supplies the connection capability privately, never in argv or a log.
  for await (const chunk of process.stdin) {
    input = Buffer.concat([input, Buffer.from(chunk)]);
    if (process.argv[2] && input.length > 64 * 1024) throw new Error("bootstrap_too_large");
    const newline = input.indexOf(10);
    if (newline < 0) continue;
    let data;
    try {
      data = JSON.parse(input.subarray(0, newline).toString("utf8"));
    } catch {
      throw new Error("invalid_bootstrap_json");
    }
    if (process.argv[2] === "history" || process.argv[2] === "history-info") {
      if (typeof data.session_id !== "string" || typeof data.cwd !== "string")
        throw new Error("invalid_history_request");
      if (process.argv[2] === "history-info") {
        const info = await historyInfo(data.session_id, data.cwd);
        process.stdout.write(JSON.stringify([info.fileSize, info.lastModified]) + "\n");
      } else {
        process.stdout.write(JSON.stringify(await readHistory(data.session_id, data.cwd)) + "\n");
      }
      return;
    }
    const config = bootstrap(data);
    await serve(config);
    return;
  }
  throw new Error("bootstrap_missing");
}

main().catch((error: NodeJS.ErrnoException) => {
  // Filesystem errors can include private bootstrap paths.
  console.error(
    "Claude Code host could not start.",
    error?.syscall ? `${error.syscall}: ${error.code}` : error,
  );
  process.exitCode = 1;
});
