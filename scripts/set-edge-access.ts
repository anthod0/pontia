#!/usr/bin/env bun

import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { isIP } from "node:net";
import { createInterface } from "node:readline/promises";
import { fileURLToPath } from "node:url";

export type AccessScope = "private" | "public";

export interface CommandInput {
  edgeId: string;
  accessScope: AccessScope;
}

export interface EdgeRecord {
  id: string;
  name: string;
  tunnelUrl: string;
  accessScope: AccessScope;
}

export interface D1Client {
  findEdge(edgeId: string): Promise<EdgeRecord | null>;
  setEdgeAccess(edgeId: string, tunnelUrl: string, accessScope: AccessScope): Promise<void>;
}

export interface Prompter {
  question(message: string): Promise<string>;
  close(): void;
}

export interface CommandDependencies {
  d1: D1Client;
  prompter: Prompter;
  write(message: string): void;
  writeError(message: string): void;
}

const REPOSITORY_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const CLOUD_ROOT = join(REPOSITORY_ROOT, "apps", "cloud");
export const UUID_V7_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export function parseCommandInput(args: readonly string[]): CommandInput {
  if (args.length !== 2) {
    throw new Error("Usage: ./scripts/set-edge-access.ts <edge-id> <public|private>");
  }
  const [edgeId, accessScope] = args;
  if (!UUID_V7_PATTERN.test(edgeId)) {
    throw new Error("Edge ID must be a canonical lowercase UUIDv7.");
  }
  if (accessScope !== "public" && accessScope !== "private") {
    throw new Error("Access scope must be public or private.");
  }
  return { edgeId, accessScope };
}

function sqlString(value: string): string {
  if (value.includes("\0")) throw new Error("SQL values cannot contain NUL bytes.");
  return `'${value.replaceAll("'", "''")}'`;
}

export function buildEdgeLookupSql(edgeId: string): string {
  return [
    "SELECT id, name, tunnel_url, access_scope",
    "FROM edges",
    `WHERE id = ${sqlString(edgeId)}`,
    "LIMIT 1;",
    "",
  ].join("\n");
}

export function buildSetAccessSql(
  edgeId: string,
  tunnelUrl: string,
  accessScope: AccessScope,
): string {
  return [
    "UPDATE edges",
    `SET access_scope = ${sqlString(accessScope)},`,
    "    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    `WHERE id = ${sqlString(edgeId)}`,
    `  AND tunnel_url = ${sqlString(tunnelUrl)}`,
    `  AND access_scope <> ${sqlString(accessScope)}`,
    "RETURNING id, access_scope;",
    "",
  ].join("\n");
}

function edgeUsesIpAddress(tunnelUrl: string): boolean {
  let hostname: string;
  try {
    hostname = new URL(tunnelUrl).hostname;
  } catch {
    throw new Error("The edge has an invalid tunnel URL.");
  }
  const unbracketed = hostname.startsWith("[") ? hostname.slice(1, -1) : hostname;
  return isIP(unbracketed) !== 0;
}

interface WranglerResult {
  success: true;
  results?: unknown[];
}

export function parseWranglerOutput(stdout: string): WranglerResult {
  let output: unknown;
  try {
    output = JSON.parse(stdout);
  } catch {
    throw new Error("Wrangler returned invalid JSON.");
  }
  if (!Array.isArray(output) || output.length !== 1) {
    throw new Error("Wrangler returned an unexpected result.");
  }
  const result = output[0];
  if (!result || typeof result !== "object" || !("success" in result) || result.success !== true) {
    throw new Error("Wrangler reported an unsuccessful operation.");
  }
  return result as WranglerResult;
}

function parseEdgeRow(value: unknown): EdgeRecord {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Wrangler returned an invalid edge record.");
  }
  const row = value as Record<string, unknown>;
  if (
    typeof row.id !== "string" ||
    typeof row.name !== "string" ||
    typeof row.tunnel_url !== "string" ||
    (row.access_scope !== "private" && row.access_scope !== "public")
  ) {
    throw new Error("Wrangler returned an invalid edge record.");
  }
  return {
    id: row.id,
    name: row.name,
    tunnelUrl: row.tunnel_url,
    accessScope: row.access_scope,
  };
}

export function resolveWrangler(exists: (path: string) => boolean = existsSync): string {
  const name = process.platform === "win32" ? "wrangler.cmd" : "wrangler";
  for (const root of [CLOUD_ROOT, dirname(CLOUD_ROOT), REPOSITORY_ROOT]) {
    const path = join(root, "node_modules", ".bin", name);
    if (exists(path)) return path;
  }
  return name;
}

export class WranglerD1Client implements D1Client {
  async findEdge(edgeId: string): Promise<EdgeRecord | null> {
    const result = await this.execute(buildEdgeLookupSql(edgeId));
    if (!Array.isArray(result.results)) {
      throw new Error("Wrangler returned an invalid query result.");
    }
    if (result.results.length === 0) return null;
    if (result.results.length !== 1) {
      throw new Error("Wrangler returned multiple records for one edge ID.");
    }
    return parseEdgeRow(result.results[0]);
  }

  async setEdgeAccess(edgeId: string, tunnelUrl: string, accessScope: AccessScope): Promise<void> {
    const result = await this.execute(buildSetAccessSql(edgeId, tunnelUrl, accessScope));
    if (!Array.isArray(result.results) || result.results.length !== 1) {
      throw new Error(
        "The edge changed before its access could be updated; no update was confirmed.",
      );
    }
    const row = result.results[0];
    if (
      !row ||
      typeof row !== "object" ||
      Array.isArray(row) ||
      (row as Record<string, unknown>).id !== edgeId ||
      (row as Record<string, unknown>).access_scope !== accessScope
    ) {
      throw new Error("Wrangler returned an invalid update result.");
    }
  }

  async execute(sql: string): Promise<WranglerResult> {
    const config = join(CLOUD_ROOT, "wrangler.toml");
    const executable = resolveWrangler();
    let child;
    try {
      child = Bun.spawn(
        [
          executable,
          "d1",
          "execute",
          "DB",
          "--remote",
          "--config",
          config,
          "--command",
          sql,
          "--json",
          "--yes",
        ],
        { cwd: CLOUD_ROOT, stdout: "pipe", stderr: "pipe" },
      );
    } catch (error) {
      throw new Error(`Wrangler could not be started: ${errorMessage(error)}`);
    }
    const [exitCode, stdout, stderr] = await Promise.all([
      child.exited,
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
    ]);
    if (exitCode !== 0) {
      throw new Error(`Wrangler failed: ${stderr.trim() || `exit code ${exitCode}`}`);
    }
    return parseWranglerOutput(stdout);
  }
}

export async function runCommand(
  input: CommandInput,
  dependencies: CommandDependencies,
): Promise<number> {
  const { d1, prompter, write, writeError } = dependencies;
  try {
    const edge = await d1.findEdge(input.edgeId);
    if (!edge) throw new Error(`Edge ${input.edgeId} was not found in production.`);

    write("Edge:");
    write("  Environment: production");
    write(`  ID: ${edge.id}`);
    write(`  Name: ${edge.name}`);
    write(`  Tunnel URL: ${edge.tunnelUrl}`);
    write(`  Current scope: ${edge.accessScope}`);
    write(`  Target scope: ${input.accessScope}`);

    if (input.accessScope === "public" && edgeUsesIpAddress(edge.tunnelUrl)) {
      throw new Error("An edge using an IP address as its host must remain private.");
    }

    if (edge.accessScope === input.accessScope) {
      write(`\nThis edge is already ${input.accessScope}. No database changes were made.`);
      return 0;
    }

    const confirmation = (
      await prompter.question(`\nType "yes" to make this edge ${input.accessScope}: `)
    )
      .trim()
      .toLowerCase();
    if (confirmation !== "yes") {
      write("Change cancelled. No database changes were made.");
      return 0;
    }

    await d1.setEdgeAccess(input.edgeId, edge.tunnelUrl, input.accessScope);
    write(`\nEdge is now ${input.accessScope}.`);
    return 0;
  } catch (error) {
    writeError(`Failed to update edge access: ${errorMessage(error)}`);
    return 1;
  } finally {
    prompter.close();
  }
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

async function main(): Promise<number> {
  let input: CommandInput;
  try {
    input = parseCommandInput(process.argv.slice(2));
  } catch (error) {
    console.error(errorMessage(error));
    return 1;
  }

  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    console.error("This command requires an interactive terminal.");
    return 1;
  }

  const prompter = createInterface({ input: process.stdin, output: process.stdout });
  return runCommand(input, {
    d1: new WranglerD1Client(),
    prompter,
    write: console.log,
    writeError: console.error,
  });
}

if (import.meta.main) process.exitCode = await main();
