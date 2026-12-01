import type { AgentClientAuthMethod, AgentClientView } from "../../api/types";
import { readStored, writeStored } from "./webStorage";

const storageKey = "pontia.kiroIamStartUrl";
const methodId = "kiro_device_pro";
const fieldName = "identity_provider";

type AgentClientKey = Pick<AgentClientView, "client_type" | "client_key">;

function isKiroIamLogin(
  client: AgentClientKey,
  method: Pick<AgentClientAuthMethod, "id">,
): boolean {
  return client.client_type === "acp" && client.client_key === "kiro" && method.id === methodId;
}

export function agentClientLoginFields(
  client: AgentClientKey,
  method: AgentClientAuthMethod | undefined,
): Record<string, string> {
  const fields = Object.fromEntries(
    (method?.start_fields ?? []).map((field) => [field.name, field.default_value ?? ""]),
  );
  if (!method || !isKiroIamLogin(client, method)) return fields;

  const remembered = readStored(storageKey)?.trim();
  if (remembered) fields[fieldName] = remembered;
  return fields;
}

export function rememberKiroIamStartUrl(
  client: AgentClientKey,
  method: Pick<AgentClientAuthMethod, "id">,
  fields: Record<string, string>,
): void {
  if (!isKiroIamLogin(client, method)) return;
  const startUrl = fields[fieldName]?.trim();
  if (startUrl) writeStored(storageKey, startUrl);
}
