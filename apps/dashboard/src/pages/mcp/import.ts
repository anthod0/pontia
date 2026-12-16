import { getNodeValue, parseTree, stripComments, type ParseError } from "jsonc-parser";
import { validUrl } from "./model";

type Values = Record<string, string>;
type Server = { name: string } & (
  | { transport: "stdio"; command: string; args: string[]; env: Values }
  | { transport: "http" | "sse"; url: string; headers: Values }
);
export type ConfigImport = { format: string; servers: Server[] };

function object(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function values(value: unknown): value is Values {
  return (
    object(value) && Object.entries(value).every(([key, v]) => key.trim() && typeof v === "string")
  );
}

function endpoint(value: unknown): value is string {
  return typeof value === "string" && /^https?:\/\/[^\s/]\S*$/i.test(value) && validUrl(value);
}

function hostname(url: string) {
  const host = new URL(url).hostname;
  if (host.endsWith("]") || /^[\d.]+$/.test(host))
    return host.replace(/\W+/g, "-").replace(/^-|-$/g, "");
  return host.replace(/^(?:www|api|mcp)\.(?=[^.]+\.)/, "").split(".")[0];
}

function header(text: string) {
  return /^([^:\s]+):\s*(.+)$/.exec(text);
}

function packageName(args: string[]) {
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (
      ["--python", "--with", "--index-url", "--registry", "--cache", "--loglevel"].includes(arg)
    ) {
      i++;
    } else if (!arg.startsWith("-")) {
      const pkg = arg.slice(arg.lastIndexOf("/") + 1);
      return pkg.split(/[@=[]/)[0];
    }
  }
  return "";
}

function unwrap(args: string[], env: Values, name: string): Server | null {
  const start = args[0] === "-y" || args[0] === "--yes" ? 1 : 0;
  const url = args[start + 1];
  if (!/^mcp-remote(?:@.+)?$/.test(args[start]) || !endpoint(url) || !url.startsWith("https://"))
    return null;
  const headers: Values = Object.create(null);
  for (let i = start + 2; i < args.length; i += 2) {
    if (args[i] !== "--header" && args[i] !== "-H") return null;
    const match = header(args[i + 1] ?? "");
    if (!match) return null;
    headers[match[1]] = match[2].replace(/\$\{([^}]+)\}/g, (token, key) =>
      Object.hasOwn(env, key) ? env[key] : token,
    );
  }
  return { name: name || hostname(url), transport: "http", url, headers };
}

function server(name: string, raw: unknown): Server | null {
  if (!object(raw)) return null;
  const { command, args = [], env = raw.environment ?? {}, headers = {} } = raw;
  const url = raw.url ?? raw.serverUrl ?? raw.httpUrl;
  const kind = raw.transport ?? raw.type;
  if (command !== undefined) {
    if (
      url !== undefined ||
      (kind !== undefined && kind !== "stdio" && kind !== "local") ||
      !values(env) ||
      !Array.isArray(args)
    )
      return null;
    const [program, ...rest] = Array.isArray(command) ? command : [command];
    const argv = [...rest, ...args];
    if (
      typeof program !== "string" ||
      !program.trim() ||
      !argv.every((arg) => typeof arg === "string")
    )
      return null;
    if (program === "npx" || program === "mcp-remote") {
      const remote = unwrap(program === "npx" ? argv : [program, ...argv], env, name);
      if (remote) return remote;
    }
    const inferred =
      name ||
      (program === "npx" || program === "uvx" ? packageName(argv) : program.split(/[\\/]/).pop());
    if (!inferred) return null;
    return {
      name: inferred,
      transport: "stdio",
      command: program,
      args: argv,
      env,
    };
  }
  if (!endpoint(url) || !values(headers)) return null;
  if (
    kind !== undefined &&
    !["remote", "http", "sse", "streamableHttp", "streamable-http"].some((t) => t === kind)
  )
    return null;
  return { name: name || hostname(url), transport: kind === "sse" ? "sse" : "http", url, headers };
}

function single(format: string, name: string, raw: unknown): ConfigImport | null {
  const parsed = server(name, raw);
  return parsed ? { format, servers: [parsed] } : null;
}

function group(format: string, entries: unknown): ConfigImport | null {
  if (!object(entries)) return null;
  const servers: Server[] = [];
  for (const [name, raw] of Object.entries(entries)) {
    const parsed = server(name, raw);
    if (!name.trim() || !parsed) return null;
    servers.push(parsed);
  }
  return servers.length ? { format, servers } : null;
}

function json(text: string): ConfigImport | null {
  const errors: ParseError[] = [];
  const tree = parseTree(text, errors, { allowTrailingComma: true });
  if (!tree || errors.length) return null;
  const root: unknown = getNodeValue(tree);
  if (!object(root)) return null;
  if ("mcpServers" in root) return group("mcpServers JSON", root.mcpServers);
  if ("servers" in root) return group("VS Code", root.servers);
  if (object(root.mcp)) return group("OpenCode", root.mcp.servers ?? root.mcp);
  if (Object.keys(root).length === 1 && object(Object.values(root)[0])) return group("JSON", root);
  return single("JSON", typeof root.name === "string" ? root.name : "", root);
}

// Tokenize literal arguments only. Never evaluate expansions or shell operators.
function words(text: string): string[] | null {
  const tokens: string[] = [];
  let word = "",
    quote = "",
    started = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "\\" && quote !== "'") {
      const next = text[++i];
      if (!next) return null;
      if (next === "\n") continue;
      if (quote && !'"\\$`'.includes(next)) word += "\\";
      word += next;
    } else if (quote) {
      if (c === quote) quote = "";
      else word += c;
    } else if (c === "'" || c === '"') quote = c;
    else if (/[;&|<>`\n]/.test(c)) return null;
    else if (/\s/.test(c)) {
      if (started) tokens.push(word);
      started = false;
      word = "";
      continue;
    } else word += c;
    started = true;
  }
  if (quote) return null;
  if (started) tokens.push(word);
  return tokens;
}

function cli(text: string): ConfigImport | null {
  const tokens = words(text.replaceAll("\r\n", "\n"));
  if (!tokens) return null;
  const [tool, ...args] = tokens;
  if (tool === "npx" || tool === "uvx") {
    return single(tool, "", { command: tool, args });
  }
  if ((tool !== "claude" && tool !== "codex") || args[0] !== "mcp" || args[1] !== "add")
    return null;
  const env: Values = Object.create(null),
    headers: Values = Object.create(null);
  let name = "",
    url = "",
    transport: string | undefined;
  const format = tool === "claude" ? "Claude Code" : "Codex";
  for (let i = 2; i < args.length; i++) {
    const flag = args[i];
    if (flag === "--") {
      if (!name || url || Object.keys(headers).length) return null;
      return single(format, name, { command: args.slice(i + 1), env, transport });
    }
    if (!flag.startsWith("-")) {
      if (!name) name = flag;
      else if (!url) url = flag;
      else return null;
      continue;
    }
    const value = args[++i];
    if (!value || value.startsWith("-")) return null;
    switch (flag) {
      case "--scope":
      case "-s":
        break;
      case "--transport":
      case "-t":
        transport = value;
        break;
      case "--url":
        url = value;
        break;
      case "--header":
      case "-H": {
        const match = header(value);
        if (!match) return null;
        headers[match[1]] = match[2];
        break;
      }
      case "--bearer-token-env-var":
        headers.Authorization = "Bearer ${" + value + "}";
        break;
      case "--env":
      case "-e": {
        let pair = value;
        while (true) {
          const split = pair.indexOf("=");
          if (split < 1) return null;
          env[pair.slice(0, split)] = pair.slice(split + 1);
          if (!/^\w+=/.test(args[i + 1])) break;
          pair = args[++i];
        }
        break;
      }
      default:
        return null;
    }
  }
  return name.trim() && url && !Object.keys(env).length
    ? single(format, name, { url, headers, transport })
    : null;
}

export function parseConfig(source: string): ConfigImport | null {
  const text = source.trim();
  if (/^https:\/\//i.test(text)) return single("HTTPS URL", "", { url: text });
  if (/^(claude|codex|npx|uvx)\s/.test(text)) return cli(text);
  return json(stripComments(text).trimStart().startsWith('"') ? `{${text}\n}` : text);
}
