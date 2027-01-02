export type JsonObject = Record<string, unknown>;

export type BotAvatarColor =
  | "blue"
  | "aqua"
  | "green"
  | "yellow"
  | "orange"
  | "purple"
  | "indigo"
  | "brown"
  | "rose";
export type BotAvatarShape =
  | "classic"
  | "mochi"
  | "cloud"
  | "drop"
  | "blob"
  | "ghost"
  | "onigiri"
  | "egg"
  | "pudding";

export interface BotConfiguration {
  name: string;
  description: string | null;
  avatar_shape: BotAvatarShape;
  avatar_color: BotAvatarColor;
  client_type: string;
  client_key: string;
  model: string;
  reasoning_effort: string | null;
}

export interface Bot extends BotConfiguration {
  archived_at?: string | null;
  created_at?: string;
  bot_id: string;
}

export interface BotDeletionBlockers {
  running: boolean;
  helpers: SessionView[];
}

export type BotWorkStatus =
  | { kind: "processing" }
  | { kind: "working"; title: string }
  | { kind: "busy" }
  | { kind: "idle" };

export type WorkflowState =
  | "pending"
  | "running"
  | "paused"
  | "blocked"
  | "failed"
  | "completed"
  | "cancelled";

export type WorkflowNodeStatus =
  | "pending"
  | "starting"
  | "running"
  | "waiting_for_interaction"
  | "paused"
  | "blocked"
  | "cancelled"
  | "completed"
  | "failed"
  | "unknown";

export interface WorkflowListItemView {
  workflow_id: string;
  title: string;
  state: WorkflowState;
  initiator_session_id: string | null;
  origin: { application_id: string; reference: string } | null;
  failure?: FailureInfo | null;
  failure_message: string | null;
  agent_completed_count: number;
  agent_active_count: number;
  agent_total_count: number;
  current_phase_name: string | null;
  node_statuses: WorkflowListNodeStatusView[];
  started_at: string | null;
  completed_at: string | null;
  cancelled_at: string | null;
  definition_revision: number;
  created_at: string;
  updated_at: string;
  elapsed_ms: number;
  observation_error: string | null;
}

export interface WorkflowListNodeStatusView {
  id: string;
  node_id: string;
  status: WorkflowNodeStatus;
}

export interface SessionWorkflowView {
  has_related_workflows: boolean;
  agent_node: { workflow_id: string; node_id: string } | null;
}

export interface WorkflowNodeView {
  id: string;
  node_id: string;
  depends_on: string[];
  phase: string;
  title: string;
  instructions: string;
  execution_profile_id: string | null;
  execution_profile_name: string | null;
  client_type: string | null;
  client_key: string | null;
  model: string | null;
  status: WorkflowNodeStatus;
  session_id: string | null;
  session_state: string | null;
  completed_at: string | null;
  final_reply: string | null;
  blocked_reason: string | null;
  failure?: FailureInfo | null;
  failure_message: string | null;
}

export interface WorkflowDetailView extends Omit<
  WorkflowListItemView,
  "agent_active_count" | "current_phase_name" | "node_statuses" | "observation_error"
> {
  cwd: string;
  blocked_reason: string | null;
  active_node_ids: string[];
  nodes: WorkflowNodeView[];
}

export interface WorkflowCancelResult {
  workflow: Pick<WorkflowDetailView, "workflow_id" | "state">;
  control: {
    exit_requested_session_ids: string[];
    exit_request_failed_session_ids: string[];
  };
}

// What the sidebar shows for each Bot, taken from its latest message page.
export type BotSummary = Pick<
  BotMessagePage,
  "status" | "open_todo_count" | "main_open_todo_count" | "file_link_session"
> & { latest?: BotEntry };

export type BotClient = Pick<
  AgentClientView,
  "id" | "name" | "client_type" | "client_key" | "version"
>;

export type BotTopicColor = Exclude<BotAvatarColor, "brown">;
export interface BotTopicRef {
  id: string;
  title: string;
  color: BotTopicColor;
}
export type BotTopicFilter = "open" | "todo" | "archived";
export interface BotTopicSummary extends BotTopicRef {
  status: "open" | "archived";
  work_status: BotWorkStatus;
  archived_at: string | null;
  pinned: boolean;
  bot_id: string;
  root_message_id: string | null;
  created_at: string;
  last_activity_at: string;
  message_count: number;
  reply_count: number;
  open_todo_count: number;
  summary: string | null;
  summary_updated_at: string | null;
  root_summary: string | null;
  latest_reply: (Pick<BotMessage, "id" | "kind" | "created_at"> & { summary: string }) | null;
}
export interface BotTopicListPage {
  topics: BotTopicSummary[];
  next_before: string | null;
}
export interface BotTopicMessageEntry extends BotMessage {
  membership: "root" | "context" | "reply";
}
export interface BotTopicMessagesPage {
  topic: BotTopicSummary;
  root_message: BotMessage | null;
  entries: (
    | BotTopicMessageEntry
    | ((BotPeerMessage | BotTriggerEvent | BotWorkflowEntry | BotNotice) & { membership?: never })
  )[];
  next_before: string | null;
}
export interface BotMessage {
  failure?: FailureInfo | null;
  no_reply: boolean;
  topics?: BotTopicRef[];
  root_topic?: BotTopicSummary;
  id: string;
  kind: "user_input" | "bot_reply";
  bookmarked_at?: string | null;
  todo?:
    | { state: "open"; by: "user" | "bot"; at: string }
    | { state: "done"; by: "user" | "bot"; at: string; message_id?: string }
    | null;
  content: string;
  status: "normal" | "failed";
  created_at: string;
}

export interface BotMessageContext {
  messages: BotMessage[];
  truncated: boolean;
}

export type BotTodoFilter = { topic_id: string } | { main_only: "true" };
export type BotSearchType = "all" | "file" | "image";

/** A file a Bot chat message refers to, read from the message text. */
export interface BotMessageAttachment {
  source: "user_upload" | "attachment_block" | "markdown_link";
  media_kind: "file" | "image";
  path: string;
  name: string;
}

export interface BotSearchHit extends BotMessage {
  /** The matching files of the message, for file and image searches. */
  attachments?: BotMessageAttachment[];
}

export interface BotMessageSearchPage {
  messages: BotSearchHit[];
  next_before: string | null;
}

export interface BotNotice {
  id: string;
  kind:
    | "turn.failed"
    | "turn.dispatch_failed"
    | "session.error"
    | "session.exited"
    | "bot.generation_failed";
  failure: FailureInfo;
  session_id: string | null;
  turn_id: string | null;
  created_at: string;
}

export interface BotWorkflowEntry {
  state?: WorkflowState;
  failure?: { summary: string } | null;
  id: string;
  kind: "workflow";
  workflow_id: string;
  title: string;
  created_at: string;
}

export interface BotPeerMessage {
  failure?: FailureInfo | null;
  id: string;
  kind: "peer_message";
  thread_id: string;
  reply_to_id: string | null;
  from_bot_id: string;
  to_bot_id: string;
  from_topic_id: string | null;
  to_topic_id: string | null;
  from_topic_title?: string;
  to_topic_title?: string;
  content: string;
  hop: number;
  delivery_status: "pending" | "accepted" | "queued" | "failed" | "unknown";
  created_at: string;
}

export interface BotTriggerEvent {
  kind: "trigger_event";
  id: string;
  failure?: never;
  trigger_id: string | null;
  trigger_name: string;
  source_kind: import("./triggers").Trigger["source_kind"];
  note: string | null;
  created_at: string;
  event_kind: Exclude<import("./triggers").TriggerEvent["event_kind"], "suppressed">;
  delivery_status: import("./triggers").TriggerEvent["delivery_status"] | "target_unavailable";
  delivery_error: string | null;
  summary: string;
  payload: import("./triggers").TriggerEvent["payload"] & {
    entries?: string[];
    path?: string;
    changes?: { name: string; change: string }[];
  };
}

export type BotEntry = BotTriggerEvent | BotMessage | BotNotice | BotWorkflowEntry | BotPeerMessage;

export interface BotMessagePage {
  main_open_todo_count: number;
  open_todo_count: number;
  bot: Bot;
  status: BotWorkStatus;
  generation_notice: null;
  notice_session_id: string | null;
  file_link_session: { session_id: string; workspace: string | null } | null;
  entries: BotEntry[];
  next_before: string | null;
}

export interface AgentClientQuotaWindow {
  id: string;
  label: string;
  group?: string;
  scope?: string;
  window_seconds?: number;
  remaining_percent?: number;
  used_percent?: number;
  resets_at?: string;
  severity: "normal" | "warning" | "critical" | "exhausted";
  is_primary: boolean;
}

export interface AgentClientQuotaBalance {
  id: string;
  label: string;
  kind: "prepaid" | "allowance" | "overage_cap";
  unit: "credits" | "currency";
  currency?: string;
  remaining?: number;
  used?: number;
  limit?: number;
  remaining_percent?: number;
  unlimited: boolean;
  enabled: boolean;
  resets_at?: string;
}

export interface AgentClientQuota {
  client_type: string;
  client_key: string;
  state:
    | "available"
    | "unauthenticated"
    | "not_applicable"
    | "rate_limited"
    | "unavailable"
    | "unsupported";
  error_code?: "timeout" | "unauthenticated" | "unavailable" | "rate_limited";
  windows: AgentClientQuotaWindow[];
  balances: AgentClientQuotaBalance[];
  checked_at: string;
  stale: boolean;
  plan?: { plan?: string; account_label?: string };
  usage_allowed?: boolean;
  source?: "active_poll" | "passive_event" | "merged";
  fetched_at?: string;
  next_refresh_at?: string;
  detail?: string;
}

export interface AgentClientView {
  id: string;
  client_type: string;
  client_key: string;
  name: string;
  short_id: string;
  enabled: boolean;
  detection: {
    status: "detected" | "not_detected" | "unknown";
    detail: string | null;
  };
  setup: {
    status: "initialized" | "required" | "not_required" | "unknown";
    detail?: string;
  };
  setup_command: string | null;
  update_check: {
    status: "update_available" | "up_to_date" | "unknown" | "unsupported";
    update_available: boolean;
    latest_version: string | null;
    checked_at: string | null;
    stale: boolean;
    error: string | null;
    unavailable_reason: string | null;
  };
  upgrade: {
    supported: boolean;
    unavailable_reason: string | null;
    active_session_count: number | null;
  };
  install?: AgentClientInstallDetails;
  auth_supported: boolean;
  quota_supported: boolean;
  default_model_editable: boolean;
  version: string | null;
  version_checked_at: string | null;
  has_record: boolean;
  created_at: string | null;
  updated_at: string | null;
}

export interface AgentClientInstallPrerequisite {
  id: string;
  label: string;
  required: boolean;
  satisfied: boolean;
  detected_detail: string | null;
  missing_hint: string | null;
}

export interface AgentClientInstallMethod {
  id: string;
  label: string;
  recommended: boolean;
  supported_on_platform: boolean;
  source_summary: string;
  target_summary: string;
  prerequisites: AgentClientInstallPrerequisite[];
  ready: boolean;
}

export interface AgentClientAuthGuidance {
  login_command: string | null;
  headless_login_command: string | null;
  env_vars: string[];
  docs_url: string | null;
}

export interface AgentClientInstallDetails {
  supported: boolean;
  provenance:
    | "not_installed"
    | "pontia_managed"
    | "vendor_native"
    | "npm_global"
    | "bun_global"
    | "pnpm_global"
    | "homebrew_cask"
    | "homebrew"
    | "external_unmanaged";
  available_actions: string[];
  methods: AgentClientInstallMethod[];
  auth: AgentClientAuthGuidance;
}

export interface AgentClientOperationState {
  id: string;
  client_type: string;
  client_key: string;
  method_id: string | null;
  action: "install" | "upgrade" | "setup";
  from_version: string | null;
  to_version: string | null;
  restart_required: boolean;
  restart_pending: boolean;
  phase: "preflight" | "upgrading" | "installing" | "verifying" | "setting_up" | "done";
  status: "running" | "succeeded" | "failed" | "cancelled";
  cancel_requested: boolean;
  error: string | null;
}

export interface AgentClientOperation extends AgentClientOperationState {
  log_size: number;
  output_offset: number;
  next_offset: number;
  output: string;
}

export interface AgentClientAuthStatus {
  subscription_account?: boolean;
  method_id?: string;
  state: "authenticated" | "unauthenticated" | "expired" | "unknown" | "unsupported";
  account?: { label?: string; plan?: string; provider?: string; workspace?: string };
  detail?: string;
  checked_at: string;
  methods: AgentClientAuthMethod[];
  supports_logout: boolean;
  active_session_id?: string;
}

export interface AgentClientAuthMethod {
  id: string;
  label: string;
  description?: string;
  kind: "device_code" | "oauth_loopback_relay" | "o_auth_code_paste" | "api_key";
  recommended: boolean;
  remote_compatible: boolean;
  start_fields: AgentClientAuthField[];
}

export interface AgentClientAuthField {
  name: string;
  label: string;
  kind:
    | { type: "text" | "url" | "secret" }
    | { type: "select"; options: Array<{ value: string; label: string }> };
  required: boolean;
  placeholder?: string;
  default_value?: string;
  description?: string;
}

export interface AgentClientAuthProbe {
  first_probe: boolean;
  agent_clients: Array<{
    client_type: string;
    client_key: string;
    auth: AgentClientAuthStatus;
  }>;
}

export type AgentClientAuthStep =
  | { type: "pending"; message?: string }
  | {
      type: "device_code";
      verification_url: string;
      user_code: string;
      expires_in_secs?: number;
      message?: string;
    }
  | {
      type: "browser_redirect";
      auth_url: string;
      relay_mode: "paste_callback_url" | "paste_auth_code" | "auto_local_callback";
      callback_hint?: string;
      message?: string;
    }
  | { type: "await_input"; prompt: string; fields: AgentClientAuthField[] }
  | { type: "completing"; message?: string }
  | { type: "succeeded"; status: AgentClientAuthStatus }
  | { type: "failed"; code: string; message: string; retryable: boolean }
  | { type: "cancelled"; message?: string };

export interface AgentClientAuthSession {
  session_id: string;
  client_type: string;
  client_key: string;
  method_id: string;
  state:
    | "starting"
    | "awaiting_user"
    | "completing"
    | "succeeded"
    | "failed"
    | "cancelled"
    | "timed_out";
  step: AgentClientAuthStep;
  sequence: number;
  created_at: string;
  updated_at: string;
  expires_at: string;
  terminal_at?: string;
}

export type SessionState =
  | "created"
  | "starting"
  | "idle"
  | "busy"
  | "waiting_for_interaction"
  | "interrupted"
  | "exited"
  | "error";
export type TurnState = "queued" | "running" | "completed" | "failed" | "interrupted";
export type TurnTopologyStatus = "unknown" | "root" | "linked";
export type MessageMode = "immediate" | "queue" | "interrupt";
export type ContextUsageCapability = "unsupported" | "estimated" | "exact";

export interface SessionCompactionAccepted {
  accepted: boolean;
  operation_id: string;
}

export interface SessionReasoningEffortAccepted {
  accepted: boolean;
}

export interface SessionCapabilities {
  steer?: boolean;
  accept_task?: boolean;
  interrupt?: boolean;
  stream_output?: boolean;
  heartbeat?: boolean;
  timeline?: boolean;
  topology?: boolean;
  branch_control?: boolean;
  fork_session?: boolean;
  manual_compaction: boolean;
  compaction_events: boolean;
  compaction_history: boolean;
  reasoning_effort_control?: boolean;
  context_usage?: ContextUsageCapability;
  [key: string]: unknown;
}

export interface ContextUsageView {
  used_tokens: number | null;
  max_tokens: number | null;
  remaining_tokens: number | null;
  usage_ratio: number | null;
  input_tokens: number | null;
  output_tokens: number | null;
  cache_tokens: number | null;
  confidence: "exact" | "estimated" | "unknown";
  observed_at: string;
}

export interface AgentProfileView {
  profile_id: string;
  name: string;
  description: string | null;
  client_type: string | null;
  client_key: string | null;
  model: string | null;
  reasoning_effort: string | null;
  use_yolo: boolean;
  system_prompt: string | null;
  created_at: string;
  updated_at: string;
}

export interface UpsertAgentProfileInput {
  profile_id: string;
  name: string;
  description?: string | null;
  client_type?: string | null;
  client_key?: string | null;
  model?: string | null;
  reasoning_effort?: string | null;
  use_yolo?: boolean;
  system_prompt?: string | null;
}

export interface SessionLineageView {
  relation_type: "fork" | string;
  parent_session_id: string;
  forked_from_turn_id: string | null;
  forked_from_client_node_id: string | null;
  parent_client_session_key: string | null;
  child_client_session_key: string | null;
  created_at: string;
}

export interface SessionCreationOption {
  supports_yolo: boolean;
  client_key: string;
  model_catalog_key?: string | null;
  id: string;
  name: string;
  client_type: string;
  metadata: JsonObject;
  version: string | null;
}

export interface SessionOwnership {
  bot_id?: string;
  application_id: string;
  schedule_id?: string;
  scheduled_for?: string;
  device_timezone?: string;
}
export interface ScheduleRun {
  run_id: string;
  schedule_id: string;
  session_id: string | null;
  workflow_id: string | null;
  failure?: FailureInfo | null;
  skip_reason: string | null;
  workflow_bot_destination?: { bot_id: string; topic_id: string | null } | null;
  workflow_progress: { state: WorkflowState; completed: number; total: number } | null;
  scheduled_for: string;
  created_at: string;
  device_timezone: string;
  session_state: SessionState | null;
  status: string;
  duration_ms: number | null;
}
interface ScheduleWorkflow {
  title: string;
  nodes: Array<
    Pick<
      WorkflowNodeView,
      "id" | "phase" | "title" | "instructions" | "depends_on" | "execution_profile_name"
    > & { execution_profile_id: string }
  >;
}

export type ScheduleProfile = {
  profile_id: string;
  name: string;
  client_type: string;
  client_key: string;
  model: string | null;
};

export type SchedulePromptPatch =
  | { prompt?: string; profile_id?: string }
  | { nodes: { id: string; instructions?: string; execution_profile_id?: string }[] };

export type Schedule = {
  schedule_id: string;
  overlap_policy: "allow" | "skip" | "cancel_previous";
  cron_expr: string;
  enabled: boolean;
  delivery_target_kind: "bot" | "session";
  delivery_target_id: string;
  delivery_topic_id: string | null;
  topic_title: string | null;
  topic_status: "open" | "archived" | null;
  target_name: string | null;
  target_state: BotWorkStatus | SessionState | null;
  profile_name: string | null;
  workspace_id: string;
  workspace_name: string | null;
  device_timezone: string;
  next_run_at: string | null;
  last_run: ScheduleRun | null;
  created_at: string;
  updated_at: string;
} & (
  | { kind: "session"; prompt: string; profile_id: string; workflow: null }
  | { kind: "workflow"; prompt: null; profile_id: null; workflow: ScheduleWorkflow }
);

export interface FailureInfo {
  category: "auth" | "quota" | "network" | "model" | "client_process" | "protocol" | "unknown";
  summary: string;
  detail?: string;
  code?: string;
  retryable: boolean;
}

export interface SessionView {
  failure: FailureInfo | null;
  ownership?: SessionOwnership | null;
  [clientDetail: string]: unknown;
  session_id: string;
  client_type: string;
  title: string | null;
  handle: string | null;
  description: string | null;
  state: SessionState | string;
  current_turn_id: string | null;
  workspace_id: string | null;
  workspace: string | null;
  pinned_at: string | null;
  archived_at: string | null;
  capabilities: SessionCapabilities;
  control_connected?: boolean;
  control_disconnected_reason?: "unsupported_protocol_version";
  timeline_unavailable_reason?: string | null;
  model: string | null;
  reasoning_effort?: string | null;
  context_usage: ContextUsageView | null;
  lineage: SessionLineageView | null;
  created_at: string;
  updated_at: string;
  metadata: JsonObject;
}

export type SessionOverviewSection = "pinned" | "archived" | "active" | "list";

export interface SessionOverviewGroupView {
  sessions: SessionView[];
}

export interface SessionOverviewListGroupView extends SessionOverviewGroupView {
  next_cursor: string | null;
}

export interface SessionOverviewView {
  groups: {
    pinned?: SessionOverviewGroupView;
    archived?: SessionOverviewGroupView;
    active?: SessionOverviewGroupView;
    list?: SessionOverviewListGroupView;
  };
}

export type WorkspaceAvailability =
  | { status: "available"; root_id: string; path: string }
  | {
      status: "unavailable";
      reason: "outside_root" | "missing_directory" | "not_directory" | "permission_denied";
    }
  | { status: "unknown"; reason: "not_checked" | "root_unavailable" | "check_failed" };

export interface WorkspaceView {
  availability: WorkspaceAvailability;
  workspace_id: string;
  canonical_path: string;
  display_path: string;
  name: string | null;
  state: string;
  metadata: JsonObject;
  created_at: string;
  updated_at: string;
  last_used_at: string | null;
}

export interface WorkspaceGitStatusView {
  workspace_id: string;
  repo_root: string | null;
  branch: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  staged_count: number;
  unstaged_count: number;
  untracked_count: number;
  conflicted_count: number;
  clean: boolean;
  state: "unknown" | "observed" | "error" | string;
  failure: string | null;
  observed_at: string | null;
  updated_at: string | null;
}

export type GitWriteOperation =
  | { action: "stage" | "unstage"; body: { all: true } | { paths: string[] } }
  | { action: "discard"; body: { paths: string[] } }
  | { action: "commit"; body: { message: string; stage_all: boolean } }
  | { action: "pull" | "push"; body?: never };

export type GitChangeGroup = "conflicted" | "staged" | "unstaged" | "untracked";

export interface GitChangedFile {
  /** Relative to the repository root; untracked directories end with "/". */
  path: string;
  orig_path?: string;
  group: GitChangeGroup;
  status: "M" | "A" | "D" | "R" | "C" | "T" | "U" | "?" | string;
  additions: number | null;
  deletions: number | null;
  binary: boolean;
}

export interface GitChangesView {
  repo_root: string | null;
  files: GitChangedFile[];
  total: number;
  truncated: boolean;
}

export interface GitDiffLine {
  kind: "context" | "add" | "delete";
  old: number | null;
  new: number | null;
  text: string;
}

export interface GitDiffView {
  path: string;
  group: GitChangeGroup;
  binary: boolean;
  hunks: { header: string; lines: GitDiffLine[] }[];
  truncated: boolean;
}

export interface GitBranch {
  /** Short name, such as `main` or `origin/main`. */
  name: string;
  /** Full ref name, such as `refs/heads/main`. */
  ref: string;
  remote: boolean;
  current: boolean;
}

export interface GitBranchesView {
  /** The checked-out branch ref, `HEAD` when detached, or null before the first commit. */
  head: string | null;
  branches: GitBranch[];
}

export interface GitCommitRef {
  name: string;
  kind: "head" | "branch" | "remote" | "tag";
}

export interface GitCommitSummary {
  refs?: GitCommitRef[];
  pushed?: boolean;
  sha: string;
  parents: string[];
  author_name: string;
  authored_at: string;
  subject: string;
}

export interface GitCommitsPage {
  commits: GitCommitSummary[];
  has_more: boolean;
}

export interface GitCommitFile {
  path: string;
  orig_path?: string;
  status: "M" | "A" | "D" | "R" | "C" | "T" | string;
  additions: number | null;
  deletions: number | null;
  binary: boolean;
}

export interface GitCommitView {
  sha: string;
  parents: string[];
  author_name: string;
  author_email: string;
  authored_at: string;
  committer_name: string;
  committed_at: string;
  subject: string;
  body: string;
  files: GitCommitFile[];
  total: number;
  truncated: boolean;
}

export interface GitCommitDiffView {
  sha: string;
  path: string;
  binary: boolean;
  hunks: { header: string; lines: GitDiffLine[] }[];
  truncated: boolean;
}

export interface WorkspaceRootView {
  root_id: string;
  label: string;
  canonical_path: string | null;
  state: string;
}

export interface WorkspaceDirectoryEntryView {
  name: string;
  path: string;
  kind: "directory" | string;
  is_workspace: boolean;
}

export interface WorkspaceDirectoryListingView {
  root_id: string;
  path: string;
  canonical_path: string;
  parent_path: string | null;
  entries: WorkspaceDirectoryEntryView[];
  warnings: string[];
}

export interface FilePickerFileView {
  path: string;
  name: string;
  kind: "directory" | "file" | string;
}

export interface FilePickerResultView {
  files: FilePickerFileView[];
  truncated: boolean;
  warnings: string[];
}

export interface RegisterWorkspaceInput {
  root_id: string;
  path: string;
  name?: string | null;
}

export interface RenameWorkspaceInput {
  name?: string | null;
}

export interface TurnView {
  turn_id: string;
  session_id: string;
  parent_turn_id: string | null;
  topology_status: TurnTopologyStatus;
  state: TurnState | string;
  input: { summary?: string; [key: string]: unknown } | null;
  output: { summary?: string; [key: string]: unknown } | null;
  failure: FailureInfo | null;
  created_at: string;
  started_at: string | null;
  completed_at: string | null;
  metadata: JsonObject;
}

export interface QueuedMessageView {
  message_id: string;
  session_id: string;
  input: string;
  metadata: JsonObject;
  created_at: string;
}

export type MessageDelivery = { status: "delivered" } | { status: "queued"; message_id: string };

/** A file of a message's attachments block. */
export interface AttachedFile {
  path: string;
  name: string;
}

export interface EventView {
  event_id: string;
  session_id: string;
  turn_id: string | null;
  source: string;
  type: string;
  time: string;
  payload: JsonObject;
}

export type ManagedToolUseInput =
  | { type: "web_search"; query: string }
  | { type: "read"; path: string; start_line?: number | null; end_line?: number | null }
  | { type: "edit"; path: string; edits_count: number }
  | { type: "write"; path: string }
  | { type: "bash"; command: string; timeout?: number | null }
  | { type: "file_changes"; changes: ManagedFileChange[] }
  | { type: "plan"; entries: ManagedPlanEntry[] };

export interface ManagedPlanEntry {
  content: string;
  priority: string;
  status: string;
}

export interface ManagedFileChange {
  path: string;
  operation: "add" | "update" | "delete";
  move_path?: string | null;
  diff: string;
}

export interface ManagedToolUse {
  tool_name: string;
  input: ManagedToolUseInput;
}

export interface TimelineItem {
  item_id: string;
  kind: string;
  raw_kind?: string | null;
  role: string | null;
  title: string | null;
  status: string | null;
  occurred_at: string | null;
  content_preview: string | null;
  turn_id?: string | null;
  call_id?: string | null;
  managed_tool_use?: ManagedToolUse | null;
}

export type TurnTimelineDirection = "forward" | "backward";

export type TurnTimelineItem = TimelineItem & { turn_id: string | null };

export type HistorySource = "native" | "file";

export interface TurnTimelinePage {
  history_source?: HistorySource | null;
  session_id: string;
  direction: TurnTimelineDirection;
  items: TurnTimelineItem[];
  next_turn_id: string | null;
}

export interface TurnTimelineGroup {
  failure: FailureInfo | null;
  history_issue?: "topology_unknown" | "range_unavailable" | "range_invalid";
  turn_id: string;
  parent_turn_id: string | null;
  state: TurnState | string;
  items: TurnTimelineItem[];
}

export interface TurnTreeHistoryPage {
  session_id: string;
  groups: TurnTimelineGroup[];
  next_from_turn_id: string | null;
}

export interface TurnTreeUpdatesPage {
  session_id: string;
  current_turn_id: string | null;
  retain_through_turn_id: string | null;
  groups: TurnTimelineGroup[];
}

export type BackfillAction = "start" | "pause" | "resume" | "cancel";

export interface SemanticStatus {
  enabled: boolean;
  assets: {
    state: "disabled" | "checking" | "downloading" | "ready" | "failed";
    downloaded_bytes: number;
    total_bytes: number;
  };
  has_data: boolean;
  indexed: number;
  unindexed: number;
  backfill: {
    status: "idle" | "running" | "paused" | "completed" | "failed";
    processed: number;
    total: number;
  };
  last_error: string | null;
}

export interface SystemSettings {
  semantic_search: { enabled: boolean };
}

export type DashboardStreamEvent =
  | { kind: "memory_semantic_changed" }
  | { kind: "system_settings_changed" }
  | { kind: "session_event"; id: string; occurred_at: string; event: EventView }
  | { kind: "session_state_changed"; session_id: string; scope: "control" | "queue" | "management" }
  | { kind: "client_health_changed"; client_type: string }
  | { kind: "session_state_resync" }
  | { kind: "history_changed"; session_id: string }
  | { kind: "interaction_changed"; session_id: string; interaction_id: string }
  | { kind: "interactions_resync" }
  | { kind: "workflow_changed"; workflow_id: string }
  | { kind: "workflows_resync" };

export interface Interaction {
  interaction_id: string;
  session_id: string;
  turn_id: string | null;
  type: "choice" | "multi_select" | "text";
  state: "pending" | "resolving" | "resolved" | "expired";
  title: string;
  description: string | null;
  options: { key: string; label: string; intent: "positive" | "negative" }[];
  allows_custom_text?: boolean;
  response: InteractionResponse | null;
  requested_at: string;
  resolved_at: string | null;
}

export type InteractionResponse =
  | { option_key?: string; custom_text?: string }
  | { option_keys: string[]; custom_text?: string }
  | { text: string };

export interface CreateSessionInput {
  mode?: "default" | "yolo";
  reasoning_effort?: string;
  model?: string;
  client_type: string;
  workspace?: string | null;
  workspace_id?: string | null;
  title?: string | null;
  handle?: string | null;
  description?: string | null;
  system_instructions?: string | null;
  include_standalone_session_instructions?: boolean;
  metadata?: JsonObject;
  initial_task?: { input: string; metadata?: JsonObject } | null;
}

export interface UpdateSessionInput {
  title?: string | null;
}

export interface CreateSessionResult {
  session: SessionView;
  initial_turn: TurnView | null;
}

export interface SubmitTurnInput {
  input: string;
  metadata?: JsonObject;
}

export interface SendMessageInput {
  input: string;
  mode?: MessageMode;
  metadata?: JsonObject;
}

export interface SubmitBranchReplayInput {
  target_turn_id: string;
  input: string;
}

export interface ApiEnvelope<T> {
  data: T | null;
  meta?: JsonObject;
  error?: { code: string; message: string } | null;
}

export interface ReasoningEffortOption {
  id: string;
  name: string;
  description: string;
}

export interface SessionModel {
  reasoning_efforts?: ReasoningEffortOption[];
  default_reasoning_effort?: string | null;
  id: string;
  name: string;
  description: string;
}

export interface AgentClientModels {
  native_efforts?: Record<string, { configured: string | null; choices: string[] }>;
  version: string | null;
  fetched_at: number;
  models: SessionModel[];
  default_model: string | null;
}

export interface ForkSessionOutcome {
  stage: "fork_unconfirmed" | "fork_failed" | "session_pending" | "session_created";
  session_id: string | null;
  error: string | null;
}

export type MemoryKind = "user" | "fact" | "lesson";
export type MemoryImportance = "low" | "normal" | "high";

export interface MemoryView {
  id: string;
  kind: MemoryKind;
  content: string;
  workspace_id: string | null;
  session_id: string | null;
  archived: boolean;
  organized: boolean;
  importance: MemoryImportance;
  occurred_at: string | null;
  sources: string | null;
  created_by: "bot" | "dreaming" | "user";
  created_at: string;
  updated_at: string;
  last_read_at: string | null;
}

export interface MemoryEdge {
  memory_a_id: string;
  memory_b_id: string;
}

export interface MemoryConnections {
  memories: MemoryView[];
  edges: MemoryEdge[];
}

export type MemoryEdit =
  | { action: "create"; input: { kind: "user"; content: string } }
  | {
      action: "update";
      input: Pick<MemoryView, "id" | "kind" | "content" | "importance" | "sources" | "occurred_at">;
    }
  | { action: "archive"; input: { id: string; archived: boolean } }
  | { action: "link"; input: MemoryEdge }
  | { action: "unlink"; input: MemoryEdge };

export interface MemoryListQuery {
  kind?: MemoryKind;
  q?: string;
  cursor?: string;
}

export interface MemoryPage {
  memories: MemoryView[];
  total: number;
  next_cursor: string | null;
}

type McpPlainValue = { kind: "plain"; value: string };
export type McpFieldInput =
  | McpPlainValue
  | { kind: "secret"; value: string }
  | { kind: "placeholder" }
  | { kind: "keep" }
  | { kind: "clear" };
export type McpFieldView = McpPlainValue | { kind: "secret"; is_set: boolean };
export type McpClient = "claude-agent" | "codex" | "acp" | `acp/${string}` | "pi";

export type McpOAuthView = {
  status: "unauthenticated" | "connected" | "expiring" | "expired" | "reauth_required";
  expires_at: number | null;
  authorized_at: number | null;
  has_refresh_token: boolean;
  granted_scope: string | null;
  client_mode: "manual" | "cimd" | "dcr";
  manual_client_id: string | null;
  manual_client_secret_is_set: boolean;
  scopes: string[];
  last_error: string | null;
};

export type McpDeviceLogin = {
  state: string;
  user_code: string;
  verification_uri: string;
  interval: number;
};

export type McpSecrets = Partial<
  Record<"headers" | "env" | "query_secrets", Record<string, string>>
>;
export type McpNotifyTarget = { bot_id: string; topic_id?: string };
export type McpServerInput = {
  preset_id?: string | null;
  auth_mode?: "none" | "oauth";
  oauth?: { client_id?: string; client_secret?: string; scopes?: string[] };
  name: string;
  enabled?: boolean;
  transport: "stdio" | "http" | "sse";
  command?: string | null;
  args?: string[];
  url?: string | null;
  env?: Record<string, McpFieldInput>;
  headers?: Record<string, McpFieldInput>;
  query_secrets?: Record<string, McpFieldInput>;
  workspace_ids: string[] | null;
  clients: McpClient[] | null;
};

export type McpServerView = Omit<
  Required<McpServerInput>,
  "env" | "headers" | "query_secrets" | "args" | "oauth"
> & {
  oauth: McpOAuthView | null;
  id: string;
  args: string[] | null;
  env: Record<string, McpFieldView>;
  headers: Record<string, McpFieldView>;
  query_secrets?: Record<string, McpFieldView>;
  created_at: string;
  updated_at: string;
};

export type DeviceSecret = {
  name: string;
  masked_preview: string;
  path: string;
  created_at: string;
  updated_at: string;
};
