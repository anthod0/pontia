import { lstatSync, realpathSync, statSync } from "node:fs";
import { dirname, isAbsolute, join, parse, relative, sep } from "node:path";

type DenyReason =
  | "EmptyPath"
  | "RootUnavailable"
  | "BaseDirInvalid"
  | "DanglingSymlink"
  | "UnresolvablePath"
  | "OutsideRoot";

type Result<T> = { ok: true; value: T } | { ok: false; reason: DenyReason };
type Options = { normalizePath?: (rawPath: string) => string };

function directory(path: string): string | undefined {
  try {
    if (!path) return;
    const resolved = realpathSync.native(path);
    if (statSync(resolved).isDirectory()) return resolved;
  } catch {
    return;
  }
}

function inside(root: string, path: string): boolean {
  const suffix = relative(root, path);
  return suffix !== ".." && !suffix.startsWith(".." + sep) && !isAbsolute(suffix);
}

export function checkBotWriteTarget(
  botRoot: string,
  baseDir: string,
  rawPath: string,
  options?: Options,
): Result<string> {
  const root = directory(botRoot);
  if (!root) return { ok: false, reason: "RootUnavailable" };
  if (!rawPath) return { ok: false, reason: "EmptyPath" };
  const base = directory(baseDir);
  if (!base) return { ok: false, reason: "BaseDirInvalid" };
  try {
    const target = options?.normalizePath ? options.normalizePath(rawPath) : rawPath;
    if (!target) return { ok: false, reason: "EmptyPath" };
    const prefix = parse(target).root;
    let resolved = prefix || base;
    let newPath = false;
    let isDirectory = true;
    for (const part of target.slice(prefix.length).split(sep)) {
      if (!part || part === ".") continue;
      if (!isDirectory) return { ok: false, reason: "UnresolvablePath" };
      if (part === "..") {
        resolved = dirname(resolved);
        if (newPath && !inside(root, resolved)) return { ok: false, reason: "OutsideRoot" };
        continue;
      }
      const next = join(resolved, part);
      const metadata = lstatSync(next, { throwIfNoEntry: false });
      if (!metadata) {
        if (!inside(root, resolved)) return { ok: false, reason: "OutsideRoot" };
        newPath = true;
        resolved = next;
      } else if (metadata.isSymbolicLink()) {
        try {
          resolved = realpathSync.native(next);
        } catch (error) {
          if ((error as NodeJS.ErrnoException).code === "ENOENT")
            return { ok: false, reason: "DanglingSymlink" };
          throw error;
        }
        isDirectory = statSync(resolved).isDirectory();
      } else {
        resolved = next;
        isDirectory = metadata.isDirectory();
      }
    }
    if (!isDirectory && (target.endsWith(sep) || target.endsWith(sep + ".")))
      return { ok: false, reason: "UnresolvablePath" };
    return inside(root, resolved)
      ? { ok: true, value: resolved }
      : { ok: false, reason: "OutsideRoot" };
  } catch {
    return { ok: false, reason: "UnresolvablePath" };
  }
}

export function checkAllBotWriteTargets(
  botRoot: string,
  baseDir: string,
  targets: readonly string[],
  options?: Options,
): Result<string[]> {
  if (!targets.length) return { ok: false, reason: "EmptyPath" };
  const paths: string[] = [];
  for (const target of targets) {
    const result = checkBotWriteTarget(botRoot, baseDir, target, options);
    if (!result.ok) return result;
    paths.push(result.value);
  }
  return { ok: true, value: paths };
}
