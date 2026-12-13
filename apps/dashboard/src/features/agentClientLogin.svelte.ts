import { onDestroy } from "svelte";
import { rememberKiroIamStartUrl } from "$lib/storage/kiroStartUrl";
import type {
  AgentClientAuthMethod,
  AgentClientAuthSession,
  AgentClientAuthStatus,
  AgentClientView,
} from "../api/types";
import { readSseFrames } from "../services/readSse";

type Session = AgentClientAuthSession;
type Client = AgentClientView;
export interface LoginActions {
  startLogin(client: Client, method: string, fields: Record<string, string>): Promise<Session>;
  streamLogin(client: Client, id: string, signal: AbortSignal): Promise<Response>;
  getLogin(client: Client, id: string): Promise<Session>;
  submitLoginInput(client: Client, id: string, input: unknown): Promise<Session>;
  cancelLogin(client: Client, id: string): Promise<Session>;
}

function terminal(session: Session) {
  return ["succeeded", "failed", "cancelled", "timed_out"].includes(session.state);
}

export function createAgentClientLogin(
  actions: () => LoginActions,
  signedIn: (client: Client, status: AgentClientAuthStatus) => void | Promise<void>,
  onError: (error: unknown) => void,
) {
  const sessions = $state<Record<string, Session>>({});
  const controllers = new Map<string, AbortController>();
  onDestroy(() => {
    for (const controller of controllers.values()) controller.abort();
  });

  function reset(client: Client) {
    controllers.get(client.id)?.abort();
    controllers.delete(client.id);
    delete sessions[client.id];
  }

  function update(client: Client, next: Session) {
    const current = sessions[client.id];
    if (
      current &&
      (terminal(current) ||
        current.session_id !== next.session_id ||
        current.sequence >= next.sequence)
    )
      return;
    sessions[client.id] = next;
    if (terminal(next)) {
      controllers.get(client.id)?.abort();
      controllers.delete(client.id);
      if (next.state === "succeeded" && next.step.type === "succeeded") {
        void Promise.resolve(signedIn(client, next.step.status)).catch(onError);
      }
    }
  }

  async function start(
    client: Client,
    method: AgentClientAuthMethod,
    values: Record<string, string>,
  ) {
    if (controllers.has(client.id)) return;
    reset(client);
    const controller = new AbortController();
    controllers.set(client.id, controller);
    const { signal } = controller;
    try {
      const fields = Object.fromEntries(
        method.start_fields.map((field) => [field.name, values[field.name] ?? ""]),
      );
      rememberKiroIamStartUrl(client, method, fields);
      const session = await actions().startLogin(client, method.id, fields);
      if (signal.aborted) return;
      update(client, session);
      if (terminal(session)) return;
      const response = await actions().streamLogin(client, session.session_id, signal);
      await readSseFrames(response.body!, (frame) => {
        if (!signal.aborted) update(client, JSON.parse(frame.data) as Session);
      });
      if (!signal.aborted) {
        const latest = await actions().getLogin(client, session.session_id);
        if (!signal.aborted) update(client, latest);
      }
    } catch (cause) {
      if (!signal.aborted) {
        reset(client);
        onError(cause);
      }
    }
  }

  async function submit(client: Client, code: string, values: Record<string, string>) {
    const session = sessions[client.id];
    const input =
      session?.step.type === "browser_redirect" && session.step.relay_mode === "paste_auth_code"
        ? { type: "auth_code", code }
        : session?.step.type === "await_input"
          ? { type: "fields", values }
          : null;
    if (!input) return;
    try {
      const result = await actions().submitLoginInput(client, session.session_id, input);
      if (sessions[client.id]?.session_id === session.session_id) update(client, result);
    } catch (cause) {
      onError(cause);
    }
  }

  async function cancel(client: Client) {
    const session = sessions[client.id];
    if (session && !terminal(session)) {
      try {
        const result = await actions().cancelLogin(client, session.session_id);
        if (sessions[client.id]?.session_id === session.session_id) update(client, result);
      } catch (cause) {
        onError(cause);
        return false;
      }
    } else reset(client);
    return true;
  }
  return {
    sessions,
    start,
    submit,
    cancel,
    reset,
    running: (client: Client) => !!sessions[client.id] && !terminal(sessions[client.id]),
  };
}
