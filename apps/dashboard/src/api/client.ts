import type {
  GithubApp,
  GithubManifest,
  Trigger,
  TriggerInput,
  Destination,
  Snapshot,
  TriggerEvent,
  Preview,
} from "./triggers";
import { githubStar } from "$lib/githubStar.svelte";
import type { UploadedFile } from "$lib/uploads/message";
import type { Locale } from "$lib/i18n";
import { ApiError, isAbortError } from "./errors";

import type {
  DeviceSecret,
  McpDeviceLogin,
  McpNotifyTarget,
  McpSecrets,
  McpServerInput,
  McpServerView,
  SystemSettings,
  SemanticStatus,
  BackfillAction,
  Schedule,
  ScheduleProfile,
  SchedulePromptPatch,
  ScheduleRun,
  Interaction,
  InteractionResponse,
  ForkSessionOutcome,
  AgentClientModels,
  AgentClientQuota,
  AgentClientView,
  AgentClientOperation,
  AgentClientAuthStatus,
  AgentClientAuthProbe,
  AgentClientAuthSession,
  Bot,
  BotMessage,
  CoworkInput,
  BotMessagePage,
  BotTopicListPage,
  BotTopicMessagesPage,
  BotTopicSummary,
  BotTopicFilter,
  BotMessageContext,
  BotMessageSearchPage,
  BotSearchType,
  BotTodoFilter,
  BotClient,
  BotConfiguration,
  BotDeletionBlockers,
  AgentProfileView,
  ApiEnvelope,
  CreateSessionInput,
  CreateSessionResult,
  EventView,
  MessageDelivery,
  QueuedMessageView,
  RegisterWorkspaceInput,
  RenameWorkspaceInput,
  SessionView,
  SessionCompactionAccepted,
  SessionReasoningEffortAccepted,
  SessionCreationOption,
  SessionOverviewSection,
  SessionOverviewView,
  SubmitBranchReplayInput,
  SendMessageInput,
  TurnTimelineDirection,
  TurnTimelinePage,
  TurnTreeHistoryPage,
  TurnTreeUpdatesPage,
  UpsertAgentProfileInput,
  TurnView,
  UpdateSessionInput,
  WorkspaceDirectoryListingView,
  FilePickerResultView,
  WorkspaceGitStatusView,
  GitWriteOperation,
  GitChangeGroup,
  GitBranchesView,
  GitChangesView,
  GitCommitDiffView,
  GitCommitsPage,
  GitCommitView,
  GitDiffView,
  WorkspaceRootView,
  WorkspaceView,
  MemoryListQuery,
  MemoryPage,
  MemoryConnections,
  MemoryEdit,
  WorkflowListItemView,
  WorkflowDetailView,
  WorkflowCancelResult,
  SessionWorkflowView,
} from "./types";
import type { DeviceRuntime } from "../device/runtime";

type RequestOptions = Omit<RequestInit, "body"> & {
  body?: unknown;
  mutating?: boolean;
  retryNetworkErrors?: boolean;
  directResponse?: boolean;
  idempotency?: boolean;
};

export type ReadRequestOptions = Pick<RequestOptions, "signal">;

export function isTransientNetworkError(error: unknown): boolean {
  if (isAbortError(error)) return false;
  if (error instanceof TypeError) return true;
  if (error instanceof DOMException && error.name === "NetworkError") return true;

  const message = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return /Failed to fetch|NetworkError|ERR_NETWORK_CHANGED|ERR_INTERNET_DISCONNECTED|ERR_NETWORK_ACCESS_DENIED|Load failed/i.test(
    message,
  );
}

export function isAuthenticationFailure(status: number): boolean {
  return status === 401 || status === 403;
}

export type GetSessionOverviewOptions = {
  sections: SessionOverviewSection[];
  workspaceId?: string;
  limit?: number;
  cursor?: string;
};
export function createApi(device: DeviceRuntime) {
  const API_BASE = "/api/v1";

  const githubPath = (id: string) => `/triggers/github/apps/${encodeURIComponent(id)}`;
  const manifestPath = "/triggers/github/manifest-sessions";
  const triggerPath = (id: string) => `/triggers/${encodeURIComponent(id)}`;
  const schedulePath = (id: string) => `/schedules/${encodeURIComponent(id)}`;

  function botPath(id: string): string {
    return `/bots/${encodeURIComponent(id)}`;
  }

  async function listBots(signal?: AbortSignal, includeArchived = false): Promise<Bot[]> {
    return (
      await boundedReadRequest<{ bots: Bot[] }>(
        includeArchived ? "/bots?include_archived=true" : "/bots",
        { signal },
      )
    ).bots;
  }

  async function setBotArchived(id: string, archived: boolean): Promise<Bot> {
    const action = archived ? "archive" : "unarchive";
    return (
      await request<{ bot: Bot }>(`${botPath(id)}/${action}`, {
        method: "POST",
        retryNetworkErrors: false,
      })
    ).bot;
  }

  async function listBotClients(signal?: AbortSignal): Promise<BotClient[]> {
    return (await request<{ clients: BotClient[] }>("/bots/clients", { signal })).clients;
  }

  function setAgentClientDefaultModel(
    client: AgentClientView,
    model: string,
    reasoning_effort?: string | null,
  ): Promise<AgentClientModels> {
    return request(`${agentClientPath(client)}/default-model`, {
      method: "PUT",
      body: { model, reasoning_effort },
      mutating: true,
      idempotency: false,
      retryNetworkErrors: false,
    });
  }

  async function listAgentClientModels(
    clientType: string,
    clientKey: string,
    signal?: AbortSignal,
    workspaceId?: string,
    preferCache = false,
  ): Promise<AgentClientModels> {
    const query = new URLSearchParams({ prefer_cache: String(preferCache) });
    if (workspaceId) query.set("workspace_id", workspaceId);
    return request(
      `/agent-clients/${encodeURIComponent(clientType)}/${encodeURIComponent(clientKey)}/models?${query}`,
      { signal },
    );
  }

  function getBotMessages(
    id: string,
    page: { before?: string; around?: string; limit?: number },
    signal?: AbortSignal,
  ): Promise<BotMessagePage> {
    const query = new URLSearchParams({ ...page, limit: String(page.limit ?? 50) });
    return boundedReadRequest(`${botPath(id)}/messages?${query}`, { signal });
  }

  function searchBotMessages(
    id: string,
    page: { q: string; type: BotSearchType; before?: string },
    signal?: AbortSignal,
  ): Promise<BotMessageSearchPage> {
    const query = new URLSearchParams({ q: page.q, type: page.type });
    if (page.before) query.set("before", page.before);
    return request(`${botPath(id)}/messages/search?${query}`, { signal });
  }

  function listBotTopics(
    id: string,
    filter: BotTopicFilter,
    before?: string,
    signal?: AbortSignal,
  ): Promise<BotTopicListPage> {
    const query = new URLSearchParams({ filter });
    if (before) query.set("before", before);
    return request(`${botPath(id)}/topics?${query}`, { signal });
  }
  function getBotTopicMessages(
    id: string,
    topic: string,
    page: { before?: string; around?: string },
    signal?: AbortSignal,
  ): Promise<BotTopicMessagesPage> {
    return boundedReadRequest(
      `${botPath(id)}/topics/${encodeURIComponent(topic)}/messages?${new URLSearchParams(page)}`,
      { signal },
    );
  }
  function updateBotTopic(
    id: string,
    topic: string,
    body: Partial<Pick<BotTopicSummary, "title" | "status" | "pinned">>,
  ): Promise<{ topic: BotTopicSummary }> {
    return request(`${botPath(id)}/topics/${encodeURIComponent(topic)}`, { method: "PATCH", body });
  }
  function createBotTopic(
    id: string,
    input: {
      root_message_id?: string;
      title: string;
      include_context?: boolean;
      first_message?: string;
    },
  ): Promise<{ topic: BotTopicSummary; imported_count: number }> {
    return request(`${botPath(id)}/topics`, {
      method: "POST",
      body: input,
      retryNetworkErrors: false,
    });
  }
  function getBotBookmarks(id: string, signal?: AbortSignal): Promise<BotMessage[]> {
    return request(`${botPath(id)}/bookmarks`, { signal });
  }

  async function setBotBookmark(
    id: string,
    messageId: string,
    marked: boolean,
  ): Promise<BotMessage> {
    return (
      await request<{ message: BotMessage }>(
        `${botPath(id)}/messages/${encodeURIComponent(messageId)}/bookmark`,
        {
          method: marked ? "PUT" : "DELETE",
          retryNetworkErrors: false,
        },
      )
    ).message;
  }

  function getBotTodos(
    id: string,
    signal?: AbortSignal,
    filter?: BotTodoFilter,
  ): Promise<{ open: BotMessage[]; recently_resolved: BotMessage[] }> {
    return request(`${botPath(id)}/todos${filter ? "?" + new URLSearchParams(filter) : ""}`, {
      signal,
    });
  }

  async function setBotTodo(id: string, messageId: string, open: boolean): Promise<BotMessage> {
    return (
      await request<{ message: BotMessage }>(
        `${botPath(id)}/messages/${encodeURIComponent(messageId)}/todo`,
        {
          method: open ? "PUT" : "DELETE",
          retryNetworkErrors: false,
        },
      )
    ).message;
  }

  function getBotMessageContext(
    id: string,
    messageId: string,
    signal?: AbortSignal,
  ): Promise<BotMessageContext> {
    return request(`${botPath(id)}/messages/${encodeURIComponent(messageId)}/context`, { signal });
  }

  async function getBotInstructions(id: string, signal?: AbortSignal): Promise<string> {
    return (await request<{ content: string }>(`${botPath(id)}/instructions`, { signal })).content;
  }

  async function saveBotInstructions(id: string, content: string): Promise<void> {
    await request(`${botPath(id)}/instructions`, {
      method: "PUT",
      body: { content },
      retryNetworkErrors: false,
    });
  }

  async function saveBot(input: BotConfiguration, id?: string, locale?: Locale): Promise<Bot> {
    const path = id ? botPath(id) : "/bots";
    return (
      await request<{ bot: Bot }>(path, {
        method: id ? "PUT" : "POST",
        body: id ? input : { ...input, locale },
        retryNetworkErrors: false,
      })
    ).bot;
  }

  function getBotDeletionBlockers(id: string, signal?: AbortSignal): Promise<BotDeletionBlockers> {
    return request(`${botPath(id)}/deletion-blockers`, { signal });
  }

  async function deleteBot(id: string): Promise<void> {
    await request(botPath(id), { method: "DELETE", idempotency: false, retryNetworkErrors: false });
  }

  async function reloadBot(id: string): Promise<void> {
    await request(`${botPath(id)}/reload`, { method: "POST", retryNetworkErrors: false });
  }

  async function reloadBotTopic(id: string, topic: string): Promise<void> {
    await request(`${botPath(id)}/topics/${encodeURIComponent(topic)}/reload`, {
      method: "POST",
      retryNetworkErrors: false,
    });
  }

  type SentBotMessage = BotMessage & { delivery?: "accepted" | "queued" };

  async function sendBotMessage(
    id: string,
    content: string | { cowork: CoworkInput; files: UploadedFile[] },
    topicId?: string,
  ): Promise<SentBotMessage> {
    const message = (
      await request<{ message: SentBotMessage }>(`${botPath(id)}/messages`, {
        method: "POST",
        body: typeof content === "string" ? { content, topic_id: topicId } : content,
        retryNetworkErrors: false,
      })
    ).message;
    if (message.status !== "failed") void githubStar.recordSend();
    return message;
  }

  async function retryBotMessage(id: string, messageId: string): Promise<SentBotMessage> {
    const message = (
      await request<{ message: SentBotMessage }>(
        `${botPath(id)}/messages/${encodeURIComponent(messageId)}/retry`,
        {
          method: "POST",
          retryNetworkErrors: false,
        },
      )
    ).message;
    if (message.status !== "failed") void githubStar.recordSend();
    return message;
  }

  function agentClientPath(target: Pick<AgentClientView, "client_type" | "client_key">): string {
    return `/agent-clients/${encodeURIComponent(target.client_type)}/${encodeURIComponent(target.client_key)}`;
  }

  async function listAgentClients(): Promise<AgentClientView[]> {
    return (await request<{ agent_clients: AgentClientView[] }>("/agent-clients")).agent_clients;
  }

  async function patchAgentClient(
    target: Pick<AgentClientView, "client_type" | "client_key">,
    settings: { enabled: boolean },
  ): Promise<AgentClientView> {
    return (
      await request<{ agent_client: AgentClientView }>(agentClientPath(target), {
        method: "PATCH",
        body: settings,
        mutating: true,
        idempotency: false,
        retryNetworkErrors: false,
      })
    ).agent_client;
  }

  async function resetAgentClient(target: AgentClientView): Promise<void> {
    await request(agentClientPath(target), {
      method: "DELETE",
      mutating: true,
      idempotency: false,
      retryNetworkErrors: false,
    });
  }

  async function setupAgentClient(target: AgentClientView): Promise<AgentClientOperation> {
    return (
      await request<{ operation: AgentClientOperation }>(`${agentClientPath(target)}/setup`, {
        method: "POST",
        mutating: true,
        idempotency: false,
        retryNetworkErrors: false,
      })
    ).operation;
  }

  async function checkAgentClientUpdates(
    target?: Pick<AgentClientView, "client_type" | "client_key">,
  ): Promise<AgentClientView[]> {
    return (
      await request<{ agent_clients: AgentClientView[] }>("/agent-clients/check-updates", {
        method: "POST",
        body: target && { client_type: target.client_type, client_key: target.client_key },
        mutating: true,
      })
    ).agent_clients;
  }

  async function upgradeAgentClient(target: AgentClientView): Promise<AgentClientOperation> {
    return (
      await request<{ operation: AgentClientOperation }>(`${agentClientPath(target)}/upgrade`, {
        method: "POST",
        body: {},
        mutating: true,
        idempotency: false,
        retryNetworkErrors: false,
      })
    ).operation;
  }

  async function installAgentClient(
    target: Pick<AgentClientView, "client_type" | "client_key">,
    methodId: string,
    mode: "installOnly" | "setupAndEnable",
  ): Promise<AgentClientOperation> {
    return (
      await request<{ operation: AgentClientOperation }>(`${agentClientPath(target)}/install`, {
        method: "POST",
        body: {
          method_id: methodId,
          auto_setup: mode === "setupAndEnable",
          auto_enable: mode === "setupAndEnable",
        },
        mutating: true,
        idempotency: false,
        retryNetworkErrors: false,
      })
    ).operation;
  }

  async function getLatestAgentClientOperation(
    options: ReadRequestOptions = {},
  ): Promise<AgentClientOperation | null> {
    return (
      await request<{ operation: AgentClientOperation | null }>(
        "/agent-client-operations/latest",
        options,
      )
    ).operation;
  }

  async function getAgentClientOperation(
    id: string,
    offset: number,
    options: ReadRequestOptions = {},
  ): Promise<AgentClientOperation> {
    return (
      await request<{ operation: AgentClientOperation }>(
        `/agent-client-operations/${encodeURIComponent(id)}?offset=${offset}`,
        options,
      )
    ).operation;
  }

  async function cancelAgentClientOperation(id: string): Promise<AgentClientOperation> {
    return (
      await request<{ operation: AgentClientOperation }>(
        `/agent-client-operations/${encodeURIComponent(id)}/cancel`,
        {
          method: "POST",
          mutating: true,
          idempotency: false,
          retryNetworkErrors: false,
        },
      )
    ).operation;
  }

  async function streamAgentClientOperation(
    id: string,
    offset: number,
    signal: AbortSignal,
  ): Promise<Response> {
    const headers = new Headers();
    device.access.applyApiAuthentication(headers);
    headers.set("Last-Event-ID", String(offset));
    const response = await device.access.apiFetch(
      device.access.apiUrl(
        `${API_BASE}/agent-client-operations/${encodeURIComponent(id)}/stream?offset=${offset}`,
      ),
      {
        headers,
        credentials: device.access.apiCredentials,
        signal: device.access.apiSignal(signal),
      },
    );
    if (!response.ok || !response.body) {
      if (isAuthenticationFailure(response.status)) device.access.handleApiAuthenticationFailure();
      throw new ApiError(
        `Operation stream failed: ${response.status} ${response.statusText}`,
        "operation_stream_failed",
        response.status,
      );
    }
    return response;
  }

  async function getAgentClientQuota(target: AgentClientView, options: ReadRequestOptions) {
    return (
      await request<{ quota: AgentClientQuota }>(`${agentClientPath(target)}/quota`, {
        ...options,
        retryNetworkErrors: false,
      })
    ).quota;
  }

  async function getAgentClientAuth(
    target: AgentClientView,
    options: ReadRequestOptions = {},
  ): Promise<AgentClientAuthStatus> {
    return (
      await request<{ auth: AgentClientAuthStatus }>(`${agentClientPath(target)}/auth`, options)
    ).auth;
  }

  async function logoutAgentClient(
    target: Pick<AgentClientView, "client_type" | "client_key">,
  ): Promise<AgentClientAuthStatus> {
    return (
      await request<{ auth: AgentClientAuthStatus }>(`${agentClientPath(target)}/auth/logout`, {
        method: "POST",
        mutating: true,
        idempotency: false,
        retryNetworkErrors: false,
      })
    ).auth;
  }

  async function probeAgentClientAuth(
    options: ReadRequestOptions = {},
  ): Promise<AgentClientAuthProbe> {
    return (
      await request<{ auth_probe: AgentClientAuthProbe }>("/agent-clients/auth-probe", options)
    ).auth_probe;
  }

  async function startAgentClientLogin(
    target: AgentClientView,
    methodId: string,
    fields: Record<string, string> = {},
  ): Promise<AgentClientAuthSession> {
    return (
      await request<{ session: AgentClientAuthSession }>(
        `${agentClientPath(target)}/auth/sessions`,
        { method: "POST", body: { method_id: methodId, fields }, mutating: true },
      )
    ).session;
  }

  async function getAgentClientLoginSession(
    target: AgentClientView,
    sessionId: string,
    options: ReadRequestOptions = {},
  ): Promise<AgentClientAuthSession> {
    return (
      await request<{ session: AgentClientAuthSession }>(
        `${agentClientPath(target)}/auth/sessions/${encodeURIComponent(sessionId)}`,
        options,
      )
    ).session;
  }

  async function streamAgentClientLoginSession(
    target: AgentClientView,
    sessionId: string,
    signal: AbortSignal,
  ): Promise<Response> {
    const headers = new Headers();
    device.access.applyApiAuthentication(headers);
    const response = await device.access.apiFetch(
      device.access.apiUrl(
        `${API_BASE}${agentClientPath(target)}/auth/sessions/${encodeURIComponent(sessionId)}/stream`,
      ),
      {
        headers,
        credentials: device.access.apiCredentials,
        signal: device.access.apiSignal(signal),
      },
    );
    if (!response.ok || !response.body) {
      if (isAuthenticationFailure(response.status)) device.access.handleApiAuthenticationFailure();
      throw new ApiError(
        `Login stream failed: ${response.status} ${response.statusText}`,
        "auth_session_stream_failed",
        response.status,
      );
    }
    return response;
  }

  async function cancelAgentClientLogin(
    target: AgentClientView,
    sessionId: string,
  ): Promise<AgentClientAuthSession> {
    return (
      await request<{ session: AgentClientAuthSession }>(
        `${agentClientPath(target)}/auth/sessions/${encodeURIComponent(sessionId)}/cancel`,
        { method: "POST", mutating: true },
      )
    ).session;
  }

  async function submitAgentClientLoginInput(
    target: AgentClientView,
    sessionId: string,
    input: unknown,
  ): Promise<AgentClientAuthSession> {
    return (
      await request<{ session: AgentClientAuthSession }>(
        `${agentClientPath(target)}/auth/sessions/${encodeURIComponent(sessionId)}/input`,
        { method: "POST", body: input, mutating: true },
      )
    ).session;
  }

  async function listSessionCreationOptions(
    options: RequestOptions = {},
  ): Promise<SessionCreationOption[]> {
    return (
      await request<{ options: SessionCreationOption[] }>("/session-creation-options", options)
    ).options;
  }

  const TRANSIENT_NETWORK_RETRY_DELAYS_MS = [250, 750, 1500];

  function idempotencyKey(): string {
    return crypto.randomUUID?.() ?? `${Date.now()}-${Math.random().toString(16).slice(2)}`;
  }

  function delay(ms: number, signal?: AbortSignal | null): Promise<void> {
    if (signal?.aborted) return Promise.reject(signal.reason);
    return new Promise((resolve, reject) => {
      const cleanup = () => signal?.removeEventListener("abort", abort);
      const timeout = window.setTimeout(() => {
        cleanup();
        resolve();
      }, ms);
      const abort = () => {
        window.clearTimeout(timeout);
        cleanup();
        reject(signal!.reason);
      };
      signal?.addEventListener("abort", abort, { once: true });
    });
  }

  async function fetchWithTransientNetworkRetry(
    input: RequestInfo | URL,
    init: RequestInit,
    onNetworkFailure?: () => void,
  ): Promise<Response> {
    let attempt = 0;
    while (true) {
      try {
        return await device.access.apiFetch(String(input), init);
      } catch (error) {
        if (!isTransientNetworkError(error) || attempt >= TRANSIENT_NETWORK_RETRY_DELAYS_MS.length)
          throw error;
        onNetworkFailure?.();
        await delay(TRANSIENT_NETWORK_RETRY_DELAYS_MS[attempt], init.signal);
        attempt += 1;
      }
    }
  }

  async function listPendingInteractions(
    session: string,
    signal?: AbortSignal,
  ): Promise<Interaction[]> {
    const interactions: Interaction[] = [];
    let cursor: string | null = null;
    do {
      const query = new URLSearchParams({ state: "pending" });
      if (cursor) query.set("cursor", cursor);
      const page = await boundedReadRequest<{
        interactions: Interaction[];
        next_cursor: string | null;
      }>(`/sessions/${encodeURIComponent(session)}/interactions?${query}`, { signal });
      interactions.push(...page.interactions);
      cursor = page.next_cursor;
    } while (cursor);
    return interactions;
  }

  async function getInteraction(session: string, id: string): Promise<Interaction> {
    return (
      await request<{ interaction: Interaction }>(
        `/sessions/${encodeURIComponent(session)}/interactions/${encodeURIComponent(id)}`,
      )
    ).interaction;
  }

  async function respondInteraction(
    session: string,
    id: string,
    response: InteractionResponse,
  ): Promise<Interaction> {
    return (
      await request<{ interaction: Interaction }>(
        `/sessions/${encodeURIComponent(session)}/interactions/${encodeURIComponent(id)}/response`,
        {
          method: "PUT",
          body: response,
          idempotency: false,
          retryNetworkErrors: false,
        },
      )
    ).interaction;
  }

  async function validateExternalApiToken(candidateToken: string): Promise<void> {
    const headers = new Headers();
    headers.set("Authorization", `Bearer ${candidateToken}`);
    const response = await fetchWithTransientNetworkRetry(
      device.access.apiUrl(`${API_BASE}/auth/validate`),
      {
        headers,
        credentials: device.access.apiCredentials,
        signal: device.access.apiSignal(),
      },
    );
    const text = await response.text();
    let envelope: ApiEnvelope<unknown> | null = null;
    try {
      envelope = text ? (JSON.parse(text) as ApiEnvelope<unknown>) : null;
    } catch {
      throw new ApiError(text || response.statusText, "invalid_json", response.status);
    }
    if (!response.ok || envelope?.error) {
      throw new ApiError(
        envelope?.error?.message ?? response.statusText,
        envelope?.error?.code ?? "request_failed",
        response.status,
      );
    }
  }

  async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
    const {
      body,
      mutating,
      retryNetworkErrors,
      directResponse,
      idempotency = true,
      ...fetchOptions
    } = options;
    const headers = new Headers(fetchOptions.headers);
    device.access.applyApiAuthentication(headers);
    if (body !== undefined)
      headers.set(
        "Content-Type",
        body instanceof Blob ? "application/octet-stream" : "application/json",
      );
    if (
      idempotency &&
      (mutating || (fetchOptions.method && fetchOptions.method !== "GET")) &&
      !headers.has("Idempotency-Key")
    )
      headers.set("Idempotency-Key", idempotencyKey());

    let afterNetworkFailure = false;
    const fetchRequest =
      retryNetworkErrors === false
        ? (input: RequestInfo | URL, init: RequestInit) =>
            device.access.apiFetch(String(input), init)
        : (input: RequestInfo | URL, init: RequestInit) =>
            fetchWithTransientNetworkRetry(input, init, () => {
              afterNetworkFailure = true;
            });
    const signal = device.access.apiSignal(fetchOptions.signal);
    let response: Response;
    let text: string;
    try {
      response = await fetchRequest(device.access.apiUrl(`${API_BASE}${path}`), {
        ...fetchOptions,
        headers,
        credentials: device.access.apiCredentials,
        signal,
        body: body instanceof Blob ? body : JSON.stringify(body),
      });
      text = await response.text();
    } catch (error) {
      if (signal.aborted && isAbortError(error)) throw signal.reason;
      throw error;
    }
    let envelope: ApiEnvelope<T> | null = null;
    try {
      envelope = text ? (JSON.parse(text) as ApiEnvelope<T>) : null;
    } catch {
      throw new ApiError(text || response.statusText, "invalid_json", response.status);
    }
    if (!response.ok || envelope?.error) {
      if (
        isAuthenticationFailure(response.status) &&
        !(
          response.status === 403 &&
          (path === "/trigger-secrets" || path.startsWith("/trigger-secrets/"))
        )
      )
        device.access.handleApiAuthenticationFailure();
      throw new ApiError(
        envelope?.error?.message ?? response.statusText,
        envelope?.error?.code ?? "request_failed",
        response.status,
        afterNetworkFailure,
        envelope?.meta,
      );
    }
    if (directResponse) return envelope as T;
    if (!envelope || envelope.data === null) {
      throw new ApiError("Response did not include data.", "missing_data", response.status);
    }
    return envelope.data;
  }

  // Snapshot consumers coalesce refreshes. Bound reads so a stalled connection
  // cannot hold their in-flight slot forever, including while reading the body.
  function boundedReadRequest<T>(path: string, options: RequestOptions): Promise<T> {
    const timeout = AbortSignal.timeout(15_000);
    const signal = options.signal ? AbortSignal.any([options.signal, timeout]) : timeout;
    return request<T>(path, { ...options, signal });
  }

  async function listMemories(
    query: MemoryListQuery,
    options: ReadRequestOptions = {},
  ): Promise<MemoryPage> {
    const params = new URLSearchParams();
    if (query.q) params.set("q", query.q);
    if (query.kind) params.set("kind", query.kind);
    if (query.cursor) params.set("cursor", query.cursor);
    const search = params.toString();
    return boundedReadRequest<MemoryPage>(`/memories${search ? `?${search}` : ""}`, options);
  }

  async function listAgentProfiles(options: ReadRequestOptions = {}): Promise<AgentProfileView[]> {
    return (
      await boundedReadRequest<{ agent_profiles: AgentProfileView[] }>("/agent-profiles", options)
    ).agent_profiles;
  }

  async function getAgentProfile(
    profileId: string,
    options: ReadRequestOptions = {},
  ): Promise<AgentProfileView> {
    return (
      await boundedReadRequest<{ agent_profile: AgentProfileView }>(
        `/agent-profiles/${encodeURIComponent(profileId)}`,
        options,
      )
    ).agent_profile;
  }

  async function createAgentProfile(input: UpsertAgentProfileInput): Promise<AgentProfileView> {
    return (
      await request<{ agent_profile: AgentProfileView }>("/agent-profiles", {
        method: "POST",
        body: input,
        mutating: true,
      })
    ).agent_profile;
  }

  async function updateAgentProfile(
    profileId: string,
    input: UpsertAgentProfileInput,
  ): Promise<AgentProfileView> {
    return (
      await request<{ agent_profile: AgentProfileView }>(
        `/agent-profiles/${encodeURIComponent(profileId)}`,
        {
          method: "PUT",
          body: input,
          mutating: true,
        },
      )
    ).agent_profile;
  }

  async function deleteAgentProfile(profileId: string): Promise<{ profile_id: string }> {
    return request<{ profile_id: string }>(`/agent-profiles/${encodeURIComponent(profileId)}`, {
      method: "DELETE",
      mutating: true,
    });
  }

  async function getSessionOverview(
    options: GetSessionOverviewOptions,
    readOptions: ReadRequestOptions = {},
  ): Promise<SessionOverviewView> {
    const query = new URLSearchParams({ sections: options.sections.join(",") });
    if (options.workspaceId !== undefined) query.set("workspace_id", options.workspaceId);
    if (options.limit !== undefined) query.set("limit", String(options.limit));
    if (options.cursor !== undefined) query.set("cursor", options.cursor);
    const timeout = AbortSignal.timeout(15_000);
    const signal = readOptions.signal ? AbortSignal.any([readOptions.signal, timeout]) : timeout;
    return request<SessionOverviewView>(`/sessions/overview?${query}`, {
      signal,
      directResponse: true,
    });
  }

  async function listWorkspaces(options: ReadRequestOptions = {}): Promise<WorkspaceView[]> {
    return (await boundedReadRequest<{ workspaces: WorkspaceView[] }>("/workspaces", options))
      .workspaces;
  }

  async function getWorkspace(workspaceId: string): Promise<WorkspaceView> {
    return (
      await boundedReadRequest<{ workspace: WorkspaceView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}`,
        {},
      )
    ).workspace;
  }

  async function registerWorkspace(input: RegisterWorkspaceInput): Promise<WorkspaceView> {
    return (
      await request<{ workspace: WorkspaceView }>("/workspaces", {
        method: "POST",
        body: input,
        mutating: true,
      })
    ).workspace;
  }

  async function renameWorkspace(
    workspaceId: string,
    input: RenameWorkspaceInput,
  ): Promise<WorkspaceView> {
    return (
      await request<{ workspace: WorkspaceView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}`,
        {
          method: "PATCH",
          body: input,
          mutating: true,
        },
      )
    ).workspace;
  }

  async function deleteWorkspace(workspaceId: string): Promise<WorkspaceView> {
    return (
      await request<{ workspace: WorkspaceView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}`,
        {
          method: "DELETE",
          mutating: true,
        },
      )
    ).workspace;
  }

  async function refreshWorkspaceGitStatus(
    workspaceId: string,
    options: ReadRequestOptions = {},
  ): Promise<WorkspaceGitStatusView> {
    return (
      await boundedReadRequest<{ git_status: WorkspaceGitStatusView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git-status/refresh`,
        { ...options, method: "POST", mutating: true },
      )
    ).git_status;
  }

  async function writeWorkspaceGit(workspaceId: string, operation: GitWriteOperation) {
    const { git_status } = await request<{ git_status: WorkspaceGitStatusView }>(
      `/workspaces/${encodeURIComponent(workspaceId)}/git/${operation.action}`,
      { method: "POST", mutating: true, retryNetworkErrors: false, body: operation.body },
    );
    return git_status;
  }

  async function getWorkspaceGitChanges(
    workspaceId: string,
    options: ReadRequestOptions = {},
  ): Promise<GitChangesView> {
    return (
      await boundedReadRequest<{ changes: GitChangesView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/changes`,
        options,
      )
    ).changes;
  }

  async function getWorkspaceGitDiff(
    workspaceId: string,
    file: { path: string; orig_path?: string; group: GitChangeGroup },
    options: ReadRequestOptions = {},
  ): Promise<GitDiffView> {
    const params = new URLSearchParams({ path: file.path, group: file.group });
    if (file.orig_path) params.set("orig_path", file.orig_path);
    return (
      await boundedReadRequest<{ diff: GitDiffView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/diff?${params}`,
        options,
      )
    ).diff;
  }

  async function getWorkspaceGitBranches(
    workspaceId: string,
    options: ReadRequestOptions = {},
  ): Promise<GitBranchesView> {
    return (
      await boundedReadRequest<{ branches: GitBranchesView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/branches`,
        options,
      )
    ).branches;
  }

  async function getWorkspaceGitCommits(
    workspaceId: string,
    ref: string,
    skip: number,
    { branch, signal }: ReadRequestOptions & { branch?: string } = {},
  ): Promise<GitCommitsPage> {
    const params = new URLSearchParams({ ref, skip: String(skip) });
    if (branch) params.set("branch", branch);
    return (
      await boundedReadRequest<{ commits: GitCommitsPage }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/commits?${params}`,
        { signal },
      )
    ).commits;
  }

  async function getWorkspaceGitCommit(
    workspaceId: string,
    sha: string,
    options: ReadRequestOptions = {},
  ): Promise<GitCommitView> {
    return (
      await boundedReadRequest<{ commit: GitCommitView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/commits/${encodeURIComponent(sha)}`,
        options,
      )
    ).commit;
  }

  async function getWorkspaceGitCommitDiff(
    workspaceId: string,
    sha: string,
    file: { path: string; orig_path?: string },
    options: ReadRequestOptions = {},
  ): Promise<GitCommitDiffView> {
    const params = new URLSearchParams({ path: file.path });
    if (file.orig_path) params.set("orig_path", file.orig_path);
    return (
      await boundedReadRequest<{ diff: GitCommitDiffView }>(
        `/workspaces/${encodeURIComponent(workspaceId)}/git/commits/${encodeURIComponent(sha)}/diff?${params}`,
        options,
      )
    ).diff;
  }

  async function listWorkspaceRoots(
    options: ReadRequestOptions = {},
  ): Promise<WorkspaceRootView[]> {
    return (await request<{ roots: WorkspaceRootView[] }>("/workspace-roots", options)).roots;
  }

  async function listWorkspaceRootEntries(
    rootId: string,
    path = "",
    options: ReadRequestOptions = {},
  ): Promise<WorkspaceDirectoryListingView> {
    const query = path ? `?path=${encodeURIComponent(path)}` : "";
    return request<WorkspaceDirectoryListingView>(
      `/workspace-roots/${encodeURIComponent(rootId)}/entries${query}`,
      options,
    );
  }

  async function listWorkspaceFilePickerEntries(
    workspaceId: string,
    query = "",
    options: ReadRequestOptions & { limit?: number } = {},
  ): Promise<FilePickerResultView> {
    const params = new URLSearchParams();
    if (query) params.set("query", query);
    if (options.limit !== undefined) params.set("limit", String(options.limit));
    const path = `/workspaces/${encodeURIComponent(workspaceId)}/file-picker${params.toString() ? `?${params.toString()}` : ""}`;
    return request<FilePickerResultView>(path, { signal: options.signal });
  }

  async function createSession(input: CreateSessionInput): Promise<CreateSessionResult> {
    return request<CreateSessionResult>("/sessions", {
      method: "POST",
      body: input,
      mutating: true,
    });
  }

  async function updateSession(sessionId: string, input: UpdateSessionInput): Promise<SessionView> {
    return (
      await request<{ session: SessionView }>(`/sessions/${encodeURIComponent(sessionId)}`, {
        method: "PATCH",
        body: input,
        mutating: true,
      })
    ).session;
  }

  async function setSessionReasoningEffort(
    sessionId: string,
    reasoningEffort: string,
  ): Promise<SessionReasoningEffortAccepted> {
    return request<SessionReasoningEffortAccepted>(
      `/sessions/${encodeURIComponent(sessionId)}/reasoning-effort`,
      {
        method: "PATCH",
        body: { reasoning_effort: reasoningEffort },
        mutating: true,
      },
    );
  }

  async function pinSession(sessionId: string): Promise<SessionView> {
    return (
      await request<{ session: SessionView }>(`/sessions/${encodeURIComponent(sessionId)}/pin`, {
        method: "POST",
        mutating: true,
      })
    ).session;
  }

  async function unpinSession(sessionId: string): Promise<SessionView> {
    return (
      await request<{ session: SessionView }>(`/sessions/${encodeURIComponent(sessionId)}/unpin`, {
        method: "POST",
        mutating: true,
      })
    ).session;
  }

  async function archiveSession(sessionId: string): Promise<SessionView> {
    return (
      await request<{ session: SessionView }>(
        `/sessions/${encodeURIComponent(sessionId)}/archive`,
        {
          method: "POST",
          mutating: true,
        },
      )
    ).session;
  }

  async function unarchiveSession(sessionId: string): Promise<SessionView> {
    return (
      await request<{ session: SessionView }>(
        `/sessions/${encodeURIComponent(sessionId)}/unarchive`,
        {
          method: "POST",
          mutating: true,
        },
      )
    ).session;
  }

  async function getSession(
    sessionId: string,
    options: ReadRequestOptions = {},
  ): Promise<SessionView> {
    return (
      await boundedReadRequest<{ session: SessionView }>(
        `/sessions/${encodeURIComponent(sessionId)}`,
        options,
      )
    ).session;
  }

  async function getTurn(sessionId: string, turnId: string, options: ReadRequestOptions = {}) {
    const { turn } = await boundedReadRequest<{ turn: TurnView }>(
      `/sessions/${encodeURIComponent(sessionId)}/turns/${encodeURIComponent(turnId)}`,
      options,
    );
    return turn;
  }

  async function listTurns(
    sessionId: string,
    options: ReadRequestOptions = {},
  ): Promise<TurnView[]> {
    return (
      await boundedReadRequest<{ turns: TurnView[] }>(
        `/sessions/${encodeURIComponent(sessionId)}/turns`,
        options,
      )
    ).turns;
  }

  async function listQueue(
    sessionId: string,
    options: ReadRequestOptions = {},
  ): Promise<QueuedMessageView[]> {
    return (
      await boundedReadRequest<{ messages: QueuedMessageView[] }>(
        `/sessions/${encodeURIComponent(sessionId)}/queue`,
        options,
      )
    ).messages;
  }

  async function forkSession(
    sessionId: string,
    turnId: string,
    operationId: string,
  ): Promise<ForkSessionOutcome> {
    return request(`/sessions/${encodeURIComponent(sessionId)}/fork`, {
      method: "POST",
      body: { turn_id: turnId, operation_id: operationId },
      mutating: true,
      idempotency: false,
    });
  }

  async function sendMessage(
    sessionId: string,
    input: SendMessageInput,
    idempotencyKey?: string,
  ): Promise<MessageDelivery> {
    const headers = idempotencyKey ? { "Idempotency-Key": idempotencyKey } : undefined;
    return (
      await request<{ delivery: MessageDelivery }>(
        `/sessions/${encodeURIComponent(sessionId)}/messages`,
        { method: "POST", body: input, headers },
      )
    ).delivery;
  }

  async function submitBranchReplay(
    sessionId: string,
    input: SubmitBranchReplayInput,
  ): Promise<{ replay_id: string }> {
    return (
      await request<{ branch_replay: { replay_id: string } }>(
        `/sessions/${encodeURIComponent(sessionId)}/branch-replay`,
        { method: "POST", body: input, idempotency: false, retryNetworkErrors: false },
      )
    ).branch_replay;
  }

  async function cancelQueuedMessage(
    sessionId: string,
    messageId: string,
  ): Promise<QueuedMessageView> {
    return (
      await request<{ message: QueuedMessageView }>(
        `/sessions/${encodeURIComponent(sessionId)}/queue/${encodeURIComponent(messageId)}`,
        { method: "DELETE", mutating: true },
      )
    ).message;
  }

  async function listEvents(
    sessionId: string,
    options: ReadRequestOptions = {},
  ): Promise<EventView[]> {
    return (
      await boundedReadRequest<{ events: EventView[] }>(
        `/sessions/${encodeURIComponent(sessionId)}/events`,
        options,
      )
    ).events;
  }

  async function getTurnTimeline(
    sessionId: string,
    options: {
      direction: TurnTimelineDirection;
      historySource?: import("./types").HistorySource | null;
      turnId?: string | null;
      limit?: number;
      signal?: AbortSignal;
    },
  ): Promise<TurnTimelinePage> {
    const params = new URLSearchParams({ direction: options.direction });
    if (options.historySource) params.set("history_source", options.historySource);
    if (options.turnId) params.set("turn_id", options.turnId);
    if (options.limit !== undefined) params.set("limit", String(options.limit));
    return boundedReadRequest<TurnTimelinePage>(
      `/sessions/${encodeURIComponent(sessionId)}/turns/timeline?${params.toString()}`,
      { signal: options.signal },
    );
  }

  async function getTurnTreeHistory(
    sessionId: string,
    options: { fromTurnId?: string | null; limit?: number; signal?: AbortSignal } = {},
  ): Promise<TurnTreeHistoryPage> {
    const params = new URLSearchParams();
    if (options.fromTurnId) params.set("from_turn_id", options.fromTurnId);
    if (options.limit !== undefined) params.set("limit", String(options.limit));
    const query = params.size ? `?${params.toString()}` : "";
    return boundedReadRequest<TurnTreeHistoryPage>(
      `/sessions/${encodeURIComponent(sessionId)}/turns/tree/history${query}`,
      { signal: options.signal },
    );
  }

  async function getTurnTreeUpdates(
    sessionId: string,
    options: { fromTurnId?: string | null; signal?: AbortSignal } = {},
  ): Promise<TurnTreeUpdatesPage> {
    const params = new URLSearchParams();
    if (options.fromTurnId) params.set("from_turn_id", options.fromTurnId);
    const query = params.size ? `?${params.toString()}` : "";
    return boundedReadRequest<TurnTreeUpdatesPage>(
      `/sessions/${encodeURIComponent(sessionId)}/turns/tree/updates${query}`,
      { signal: options.signal },
    );
  }

  async function interruptSession(sessionId: string): Promise<unknown> {
    return request(`/sessions/${sessionId}/interrupt`, { method: "POST", mutating: true });
  }

  function compactSession(sessionId: string): Promise<SessionCompactionAccepted> {
    return request(`/sessions/${encodeURIComponent(sessionId)}/compact`, {
      method: "POST",
      mutating: true,
    });
  }

  async function resumeSession(sessionId: string): Promise<unknown> {
    return request(`/sessions/${sessionId}/resume`, { method: "POST", mutating: true });
  }

  async function terminateSession(sessionId: string): Promise<unknown> {
    return request(`/sessions/${encodeURIComponent(sessionId)}/exit`, {
      method: "POST",
      mutating: true,
    });
  }

  async function listWorkflows(
    filters: { botId?: string; topicId?: string; sessionId?: string },
    signal?: AbortSignal,
  ): Promise<WorkflowListItemView[]> {
    const query = new URLSearchParams();
    if (filters.botId) query.set("bot_id", filters.botId);
    if (filters.topicId) query.set("topic_id", filters.topicId);
    if (filters.sessionId) query.set("session_id", filters.sessionId);
    const search = query.size ? `?${query.toString()}` : "";
    return (await request<{ workflows: WorkflowListItemView[] }>(`/workflows${search}`, { signal }))
      .workflows;
  }

  async function getSessionWorkflow(
    sessionId: string,
    signal?: AbortSignal,
  ): Promise<SessionWorkflowView> {
    return (
      await request<{ workflow: SessionWorkflowView }>(
        `/sessions/${encodeURIComponent(sessionId)}/workflow`,
        { signal },
      )
    ).workflow;
  }

  async function getWorkflow(
    workflowId: string,
    signal?: AbortSignal,
  ): Promise<WorkflowDetailView> {
    return (
      await request<{ context: { workflow: WorkflowDetailView } }>(
        `/workflows/${encodeURIComponent(workflowId)}/context`,
        { signal },
      )
    ).context.workflow;
  }

  async function controlWorkflow(
    workflowId: string,
    action: "pause" | "resume",
  ): Promise<WorkflowDetailView> {
    return (
      await request<{ workflow: WorkflowDetailView }>(
        `/workflows/${encodeURIComponent(workflowId)}/${action}`,
        { method: "POST", retryNetworkErrors: false },
      )
    ).workflow;
  }

  function cancelWorkflow(workflowId: string): Promise<WorkflowCancelResult> {
    return request(`/workflows/${encodeURIComponent(workflowId)}/cancel`, {
      method: "POST",
      retryNetworkErrors: false,
    });
  }

  return {
    webhookReadiness: (signal?: AbortSignal) =>
      request<{ remote_ready: boolean; edge_online: boolean }>("/triggers/webhook/readiness", {
        signal,
      }),
    githubApps: (signal?: AbortSignal) => request<GithubApp[]>("/triggers/github/apps", { signal }),
    refreshGithub: (id: string, signal?: AbortSignal) =>
      request<GithubApp>(githubPath(id) + "/refresh", {
        method: "POST",
        signal,
        retryNetworkErrors: false,
      }),
    prepareGithub: (body: { redirect_url: string; setup_url: string; org?: string }) =>
      request<GithubManifest>(manifestPath, { method: "POST", body, retryNetworkErrors: false }),
    completeGithub: (body: { code: string; state: string }) =>
      request<GithubApp>(manifestPath + "/complete", {
        method: "POST",
        body,
        retryNetworkErrors: false,
      }),
    rotateGithubUrl: (id: string) =>
      request<GithubApp>(githubPath(id) + "/rotate", {
        method: "POST",
        retryNetworkErrors: false,
      }),
    githubSecret: (id: string, value: string) =>
      request<ApiEnvelope<null>>(githubPath(id) + "/secret", {
        method: "POST",
        body: { value },
        directResponse: true,
        retryNetworkErrors: false,
      }),
    unlinkGithub: (id: string, force = false) =>
      request<ApiEnvelope<null>>(githubPath(id) + (force ? "?force=true" : ""), {
        method: "DELETE",
        directResponse: true,
        retryNetworkErrors: false,
      }),
    triggerSecrets: (signal?: AbortSignal) => request<string[]>("/trigger-secrets", { signal }),
    deleteTriggerSecret: (name: string) =>
      request<{ name: string }>(`/trigger-secrets/${encodeURIComponent(name)}`, {
        method: "DELETE",
        retryNetworkErrors: false,
      }),
    revealTriggerSecret: (name: string, signal: AbortSignal) =>
      request<{ name: string; value: string }>(`/trigger-secrets/${encodeURIComponent(name)}`, {
        signal,
      }),
    createTriggerSecret: (
      body: { name: string; value: string } | { name: string; generate: true },
    ) =>
      request<{ name: string }>("/trigger-secrets", {
        method: "POST",
        body,
        retryNetworkErrors: false,
      }),
    rotateWebhookUrl: (id: string) =>
      request<Trigger>(triggerPath(id) + "/webhook/rotate", {
        method: "POST",
        retryNetworkErrors: false,
      }),
    listTriggers: (signal?: AbortSignal) => request<Trigger[]>("/triggers", { signal }),
    getTrigger: (id: string, signal?: AbortSignal) => request<Trigger>(triggerPath(id), { signal }),
    loadSnapshot: (path: string, signal?: AbortSignal) =>
      request<Snapshot>("/triggers/system-load/snapshot?disk_path=" + encodeURIComponent(path), {
        signal,
      }),
    createTrigger: (body: TriggerInput & { notify_target?: McpNotifyTarget }) =>
      request<Trigger>("/triggers", { method: "POST", body, retryNetworkErrors: false }),
    updateTrigger: (id: string, body: Partial<TriggerInput>) =>
      request<Trigger>(triggerPath(id), { method: "PATCH", body, retryNetworkErrors: false }),
    transferTrigger: (id: string, body: Destination & { enable: boolean }) =>
      request<Trigger>(triggerPath(id) + "/transfer", {
        method: "POST",
        body,
        retryNetworkErrors: false,
      }),
    setTriggerEnabled: (id: string, enabled: boolean) =>
      request<Trigger>(triggerPath(id) + (enabled ? "/enable" : "/disable"), {
        method: "POST",
        retryNetworkErrors: false,
      }),
    deleteTrigger: (id: string) =>
      request<ApiEnvelope<null>>(triggerPath(id), {
        method: "DELETE",
        directResponse: true,
        retryNetworkErrors: false,
      }),
    previewTrigger: (id: string) =>
      request<{ preview: Preview }>(triggerPath(id) + "/test", {
        method: "POST",
        body: { dry_run: true },
      }),
    fireTrigger: (id: string) =>
      request<{ event: TriggerEvent }>(triggerPath(id) + "/test", {
        method: "POST",
        body: { dry_run: false },
        retryNetworkErrors: false,
      }),
    triggerEvents: (id: string, before: string | null, signal?: AbortSignal) =>
      request<{ data: TriggerEvent[]; meta: { next_before: string | null } }>(
        triggerPath(id) +
          "/events?limit=5" +
          (before ? "&before=" + encodeURIComponent(before) : ""),
        { signal, directResponse: true },
      ),
    listScheduleProfiles: (signal?: AbortSignal) =>
      request<ScheduleProfile[]>("/schedules/profiles", { signal }),
    listSchedules: (signal?: AbortSignal) => request<Schedule[]>("/schedules", { signal }),
    getSchedule: (id: string, signal?: AbortSignal) =>
      request<Schedule>(schedulePath(id), { signal }),
    getScheduleRuns: (id: string, limit: number, signal?: AbortSignal) =>
      request<ScheduleRun[]>(`${schedulePath(id)}/runs?limit=${limit}`, { signal }),
    runSchedule: (id: string) =>
      request<ScheduleRun>(`${schedulePath(id)}/run`, {
        method: "POST",
        retryNetworkErrors: false,
      }),
    updateSchedulePrompts: (id: string, body: SchedulePromptPatch) =>
      request<string>(schedulePath(id), { method: "PATCH", body }),
    transferSchedule: (id: string, botId: string, topicId: string | null) =>
      request<string>(`${schedulePath(id)}/transfer`, {
        method: "POST",
        body: { bot_id: botId, topic_id: topicId },
        retryNetworkErrors: false,
      }),
    setScheduleEnabled: (id: string, enabled: boolean) =>
      request<string>(`${schedulePath(id)}/${enabled ? "enable" : "disable"}`, {
        method: "POST",
        retryNetworkErrors: false,
      }),
    deleteSchedule: async (id: string): Promise<void> => {
      await request<ApiEnvelope<null>>(schedulePath(id), {
        method: "DELETE",
        retryNetworkErrors: false,
        directResponse: true,
      });
    },
    getSystemSettings: (signal?: AbortSignal) =>
      boundedReadRequest<SystemSettings>("/system/settings", { signal, directResponse: true }),
    getSemanticStatus: (signal?: AbortSignal) =>
      boundedReadRequest<SemanticStatus>("/memories/semantic/status", {
        signal,
        directResponse: true,
      }),
    backfillMemories: (action: BackfillAction) =>
      request<SemanticStatus>("/memories/semantic/backfill", {
        method: "POST",
        body: { action },
        directResponse: true,
      }),
    purgeSemanticSearch: () =>
      request<SemanticStatus>("/memories/semantic/purge", {
        method: "POST",
        directResponse: true,
      }),
    patchSystemSettings: (settings: Partial<SystemSettings>) =>
      request<SystemSettings>("/system/settings", {
        method: "PATCH",
        body: settings,
        directResponse: true,
      }),
    listMcpServers: (signal?: AbortSignal) =>
      boundedReadRequest<{ mcp_servers: McpServerView[] }>("/mcp-servers", { signal }),
    getMcpServer: (id: string, signal?: AbortSignal) =>
      request<{ mcp_server: McpServerView }>(`/mcp-servers/${encodeURIComponent(id)}`, { signal }),
    createMcpServer: (body: McpServerInput & { notify_target?: McpNotifyTarget }) =>
      request<{ mcp_server: McpServerView }>("/mcp-servers", {
        method: "POST",
        body,
        retryNetworkErrors: false,
        idempotency: false,
      }),
    updateMcpServer: (id: string, body: McpServerInput) =>
      request<{ mcp_server: McpServerView }>(`/mcp-servers/${encodeURIComponent(id)}`, {
        method: "PUT",
        body,
        retryNetworkErrors: false,
        idempotency: false,
      }),
    fillMcpSecrets: (
      id: string,
      body: McpSecrets & {
        enable: boolean;
        expected_updated_at: string;
        notify_target?: McpNotifyTarget;
      },
    ) =>
      request<{ mcp_server: McpServerView }>(`/mcp-servers/${encodeURIComponent(id)}/secrets`, {
        method: "PATCH",
        body,
        retryNetworkErrors: false,
        idempotency: false,
      }),
    setMcpServerEnabled: (
      id: string,
      enabled: boolean,
      notify_target?: McpNotifyTarget,
      expected_updated_at?: string,
    ) =>
      request<{ mcp_server: McpServerView }>(`/mcp-servers/${encodeURIComponent(id)}`, {
        method: "PATCH",
        body: { enabled, notify_target, expected_updated_at },
        retryNetworkErrors: false,
        idempotency: false,
      }),
    startMcpDeviceLogin: (id: string, notify_target?: McpNotifyTarget) =>
      request<McpDeviceLogin>(`/mcp-servers/${encodeURIComponent(id)}/oauth/device/start`, {
        body: { notify_target },
        method: "POST",
        retryNetworkErrors: false,
        idempotency: false,
      }),
    pollMcpDeviceLogin: (id: string, state: string) =>
      request<{ interval: number | null }>(
        `/mcp-servers/${encodeURIComponent(id)}/oauth/device/poll`,
        {
          method: "POST",
          body: { state },
          retryNetworkErrors: false,
          idempotency: false,
        },
      ),
    startMcpOAuth: (
      id: string,
      body:
        | {
            redirect_uri: string;
            enable?: boolean;
            expected_updated_at?: string;
            notify_target?: McpNotifyTarget;
          }
        | {
            callback_mode: "loopback";
            enable?: boolean;
            expected_updated_at?: string;
            notify_target?: McpNotifyTarget;
          },
    ) =>
      request<{ authorization_url: string }>(`/mcp-servers/${encodeURIComponent(id)}/oauth/start`, {
        method: "POST",
        body,
        retryNetworkErrors: false,
        idempotency: false,
      }),
    callbackMcpOAuth: (
      id: string,
      body: { state: string; code: string } | { state: string; callback_url: string },
    ) =>
      request<{ mcp_server: McpServerView }>(
        `/mcp-servers/${encodeURIComponent(id)}/oauth/callback`,
        {
          method: "POST",
          body,
          retryNetworkErrors: false,
          idempotency: false,
        },
      ),
    logoutMcpOAuth: (id: string) =>
      request<{ mcp_server: McpServerView }>(
        `/mcp-servers/${encodeURIComponent(id)}/oauth/logout`,
        {
          method: "POST",
          retryNetworkErrors: false,
          idempotency: false,
        },
      ),
    deleteMcpServer: (id: string) =>
      request<{ id: string }>(`/mcp-servers/${encodeURIComponent(id)}`, {
        method: "DELETE",
        retryNetworkErrors: false,
      }),
    listSecrets: (
      options: ReadRequestOptions & { limit?: number; cursor?: string; name?: string } = {},
    ) => {
      const query = new URLSearchParams();
      if (options.limit !== undefined) query.set("limit", String(options.limit));
      if (options.cursor !== undefined) query.set("cursor", options.cursor);
      if (options.name !== undefined) query.set("name", options.name);
      return request<{ secrets: DeviceSecret[]; next_cursor: string | null }>(
        query.size ? `/secrets?${query}` : "/secrets",
        { signal: options.signal },
      );
    },
    async readSecretValue(name: string, signal: AbortSignal) {
      const headers = new Headers();
      device.access.applyApiAuthentication(headers);
      const response = await device.access.apiFetch(
        device.access.apiUrl(`${API_BASE}/secrets/${encodeURIComponent(name)}/value`),
        {
          headers,
          credentials: device.access.apiCredentials,
          signal: device.access.apiSignal(signal),
          cache: "no-store",
        },
      );
      if (!response.ok) {
        if (isAuthenticationFailure(response.status))
          device.access.handleApiAuthenticationFailure();
        throw new ApiError(response.statusText, "secret_read_failed", response.status);
      }
      return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
        await response.arrayBuffer(),
      );
    },
    saveSecret: (name: string, value: string, overwrite: boolean) =>
      request<DeviceSecret>(`/secrets/${encodeURIComponent(name)}?overwrite=${overwrite}`, {
        method: "PUT",
        body: new Blob([value]),
        retryNetworkErrors: false,
        idempotency: false,
      }),
    deleteSecret: (name: string) =>
      request(`/secrets/${encodeURIComponent(name)}`, {
        method: "DELETE",
        retryNetworkErrors: false,
      }),
    listBots,
    setBotArchived,
    listBotClients,
    setAgentClientDefaultModel,
    listAgentClientModels,
    listBotTopics,
    createBotTopic,
    updateBotTopic,
    getBotTopicMessages,
    getBotMessages,
    getBotMessageContext,
    searchBotMessages,
    getBotBookmarks,
    setBotBookmark,
    getBotTodos,
    setBotTodo,
    getBotInstructions,
    saveBotInstructions,
    saveBot,
    getBotDeletionBlockers,
    deleteBot,
    reloadBot,
    reloadBotTopic,
    sendBotMessage,
    retryBotMessage,
    listAgentClients,
    patchAgentClient,
    resetAgentClient,
    setupAgentClient,
    installAgentClient,
    upgradeAgentClient,
    checkAgentClientUpdates,
    getLatestAgentClientOperation,
    getAgentClientOperation,
    cancelAgentClientOperation,
    streamAgentClientOperation,
    getAgentClientAuth,
    getAgentClientQuota,
    logoutAgentClient,
    probeAgentClientAuth,
    startAgentClientLogin,
    getAgentClientLoginSession,
    streamAgentClientLoginSession,
    cancelAgentClientLogin,
    submitAgentClientLoginInput,
    listSessionCreationOptions,
    setSessionReasoningEffort,
    listPendingInteractions,
    getInteraction,
    respondInteraction,
    validateExternalApiToken,
    listAgentProfiles,
    listMemories,
    getMemoryConnections: (options: ReadRequestOptions = {}) =>
      boundedReadRequest<MemoryConnections>("/memories/graph", options),
    editMemory: (edit: MemoryEdit) =>
      request<{ affected: number }>("/memories/graph", { method: "POST", body: edit }),
    createAgentProfile,
    deleteAgentProfile,
    getAgentProfile,
    updateAgentProfile,
    getSessionOverview,
    listWorkspaces,
    getWorkspace,
    registerWorkspace,
    renameWorkspace,
    deleteWorkspace,
    refreshWorkspaceGitStatus,
    writeWorkspaceGit,
    getWorkspaceGitChanges,
    getWorkspaceGitDiff,
    getWorkspaceGitBranches,
    getWorkspaceGitCommits,
    getWorkspaceGitCommit,
    getWorkspaceGitCommitDiff,
    listWorkspaceRoots,
    listWorkspaceRootEntries,
    listWorkspaceFilePickerEntries,
    createSession,
    updateSession,
    pinSession,
    unpinSession,
    archiveSession,
    unarchiveSession,
    getSession,
    listTurns,
    getTurn,
    listQueue,
    sendMessage,
    submitBranchReplay,
    forkSession,
    cancelQueuedMessage,
    listEvents,
    getTurnTimeline,
    getTurnTreeHistory,
    getTurnTreeUpdates,
    interruptSession,
    compactSession,
    resumeSession,
    terminateSession,
    listWorkflows,
    getSessionWorkflow,
    getWorkflow,
    controlWorkflow,
    cancelWorkflow,
  };
}
