import type { Translator } from "$lib/i18n";
import type {
  AgentClientView,
  McpClient,
  McpOAuthView,
  McpFieldInput,
  McpFieldView,
  McpServerInput,
  McpServerView,
} from "../../api/types";

export type Client = Pick<AgentClientView, "client_type" | "client_key" | "name" | "enabled">;

export function isConnected(status: McpOAuthView["status"] | undefined) {
  return status === "connected" || status === "expiring";
}

export function missingSecrets(server: McpServerView) {
  return (["headers", "query_secrets", "env"] as const).flatMap((group) =>
    Object.entries(server[group] ?? {}).flatMap(([name, field]) =>
      field.kind === "secret" && !field.is_set ? [{ group, name }] : [],
    ),
  );
}

export function serverConnected(server?: McpServerView) {
  return (
    server?.enabled &&
    !missingSecrets(server).length &&
    (server.auth_mode === "none" || isConnected(server.oauth?.status))
  );
}

export function clientScope(clients: Client[], selected: McpClient[] | null, t: Translator) {
  const options = clients.flatMap(({ client_type, client_key, name, enabled }) => {
    let id: McpClient;
    if (client_type === "acp") id = `acp/${client_key}`;
    else if (client_type === "claude-agent" || client_type === "codex" || client_type === "pi")
      id = client_type;
    else return [];
    if (!enabled && !selected?.includes(id)) return [];
    return [{ id, label: name, clientType: client_type, clientKey: client_key }];
  });
  const legacy = selected?.includes("acp");
  const value = legacy
    ? options.filter((c) => c.clientType === "acp" || selected?.includes(c.id)).map((c) => c.id)
    : selected;
  const labels = selected?.map((id) =>
    id === "acp" ? t("mcp.acp") : (options.find((c) => c.id === id)?.label ?? id),
  );
  const omitted = selected && !legacy ? options.filter((c) => !selected.includes(c.id)) : [];
  const summary =
    omitted.length === 1
      ? t("mcp.except", { names: omitted[0].label })
      : labels?.join(t("mcp.join"));
  return { options, value, summary };
}

export function field(name = "", field: McpFieldView = { kind: "plain", value: "" }) {
  return {
    name,
    secret: field.kind === "secret",
    value: field.kind === "plain" ? field.value : "",
    saved: field.kind === "secret" ? field.is_set : undefined,
    replacing: false,
    visible: false,
  };
}
export type Field = ReturnType<typeof field>;

function rows(values: Record<string, McpFieldView> = {}) {
  return Object.entries(values).map(([key, value]) => field(key, value));
}

export function draft(server?: McpServerView) {
  return {
    name: server?.name ?? "",
    transport: server?.transport ?? "stdio",
    command: server?.command ?? "",
    args: server?.args?.map((value) => ({ value })) ?? [],
    auth: server?.auth_mode ?? "none",
    clientId: server?.oauth?.manual_client_id ?? "",
    secret: {
      ...field("Client Secret"),
      secret: true,
      saved: server?.oauth?.manual_client_secret_is_set || undefined,
    },
    clearSecret: false,
    scopes: server?.oauth?.scopes.join(" ") ?? "",
    url: server?.url ?? "",
    env: rows(server?.env),
    headers: rows(server?.headers),
    querySecrets: rows(server?.query_secrets),
    workspace_ids: server?.workspace_ids ?? null,
    clients: server?.clients ?? null,
  };
}
type Draft = ReturnType<typeof draft>;

function encode(row: Field): McpFieldInput {
  if (!row.secret) return { kind: "plain", value: row.value };
  if (row.saved !== undefined && !row.value) return { kind: "keep" };
  return { kind: "secret", value: row.value };
}

export function input(form: Draft): McpServerInput {
  const { name, transport, command, args, url, workspace_ids, clients } = form;
  const stdio = transport === "stdio";
  const fields = Object.fromEntries(
    (stdio ? form.env : form.headers).map((row) => [row.name, encode(row)]),
  );
  return {
    name: name.trim(),
    transport,
    auth_mode: stdio ? "none" : form.auth,
    ...(!stdio &&
      form.auth === "oauth" && {
        oauth: {
          client_id: form.clientId.trim(),
          ...(form.clearSecret || form.secret.value ? { client_secret: form.secret.value } : {}),
          scopes: form.scopes.split(/\s+/).filter(Boolean),
        },
      }),
    ...(!stdio &&
      form.querySecrets.length > 0 && {
        query_secrets: Object.fromEntries(form.querySecrets.map((row) => [row.name, encode(row)])),
      }),
    workspace_ids,
    clients,
    ...(stdio
      ? { command: command.trim(), args: args.map((arg) => arg.value), env: fields }
      : { url: url.trim(), headers: fields }),
  };
}

export function validUrl(url: string) {
  if (!URL.canParse(url)) return false;
  const parsed = new URL(url);
  return ["http:", "https:"].includes(parsed.protocol) && !parsed.username && !parsed.password;
}
