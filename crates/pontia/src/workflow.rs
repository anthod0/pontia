use std::{
    env,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
};

use clap::{Args, Subcommand};
use pontia_config::AppConfig;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const WORKFLOW_HELP: &str = "\
Requires a running service.
Start a Workflow from a Pontia Session. Send instructions to a running Agent Node with workflow send. Report a blocking problem from its Agent Node Session.

For Workflows, see https://pontia.dev/docs/workflows.md\n";

const RUN_HELP: &str = r#"Prints the Workflow ID. Paths are relative to the current directory.

JSON fields:
  Top level (all required):
    title: string
    cwd: path string
    nodes: array of node objects
  Node fields:
    Required strings: id, phase, title, instructions, execution_profile_id
    Optional: depends_on (array of node IDs; defaults to [])

Unknown fields are rejected.

Example:
  pontia workflow run --steps - <<'JSON'
  {
    "title": "Implement search",
    "cwd": ".",
    "nodes": [
      {
        "id": "research",
        "phase": "Discovery",
        "title": "Research",
        "instructions": "Research the requirements.",
        "execution_profile_id": "researcher"
      },
      {
        "id": "implement",
        "phase": "Build",
        "title": "Implement",
        "depends_on": ["research"],
        "instructions": "Implement and verify the requirements.",
        "execution_profile_id": "coder"
      }
    ]
  }
JSON

For the definition format, see https://pontia.dev/docs/workflows.md#create-a-definition
"#;

const EDIT_HELP: &str = r#"The Workflow must be paused. Only unstarted nodes can be changed.

JSON fields (all top-level fields are optional; unknown fields are rejected):
  update_nodes: array of node updates
    Required: id (string)
    Optional: phase, title, instructions, execution_profile_id (strings)
    Optional: depends_on (array of node IDs)
  add_nodes: array of node objects
    Required strings: id, phase, title, instructions, execution_profile_id
    Optional: depends_on (array of node IDs; defaults to [])
  remove_nodes: array of node IDs

Do not pass expected_revision. This command reads the current revision and includes it automatically.

Example:
  pontia workflow edit wf_release --steps - <<'JSON'
  {
    "update_nodes": [
      {
        "id": "build",
        "phase": "Build",
        "title": "Build release",
        "instructions": "Implement the revised release.",
        "execution_profile_id": "coder",
        "depends_on": ["research"]
      }
    ],
    "add_nodes": [
      {
        "id": "review",
        "phase": "Review",
        "title": "Review release",
        "instructions": "Review the implementation.",
        "execution_profile_id": "reviewer",
        "depends_on": ["build"]
      }
    ],
    "remove_nodes": ["obsolete"]
  }
JSON"#;

#[derive(Debug, Args)]
#[command(after_help = WORKFLOW_HELP)]
pub(crate) struct WorkflowCommand {
    #[command(subcommand)]
    command: WorkflowCommandKind,
}

#[derive(Debug, Subcommand)]
enum WorkflowCommandKind {
    /// Start a Workflow from a JSON definition
    #[command(after_help = RUN_HELP)]
    Run(RunArgs),
    /// List Workflows
    List(ListArgs),
    /// Show the Workflow context and active Nodes as Markdown
    Show(ShowArgs),
    /// Send instructions to the active Turn of a running Workflow node
    Send {
        #[command(flatten)]
        target: ShowArgs,
        /// Node ID from the Workflow definition
        #[arg(long, value_name = "NODE_ID")]
        node: String,
        /// Instructions to deliver
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        message: String,
    },
    /// Pause a Workflow
    Pause(ShowArgs),
    /// Resume a Workflow
    Resume(ShowArgs),
    /// Cancel a Workflow
    Cancel(ShowArgs),
    /// Edit the unstarted nodes of a paused Workflow
    #[command(after_help = EDIT_HELP)]
    Edit(EditArgs),
    /// Stop Workflow progression and report the reason to the initiator
    Block {
        #[arg(long, value_name = "TEXT")]
        reason: String,
    },
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Workflow definition as inline JSON, or - to read JSON from stdin
    #[arg(long, value_name = "JSON")]
    steps: String,
}

#[derive(Debug, Args)]
struct ListArgs {
    /// Only Workflows belonging to this Bot
    #[arg(long, value_name = "BOT_ID")]
    bot: Option<String>,
    /// Only Workflows initiated by this Session
    #[arg(long, value_name = "SESSION_ID")]
    session: Option<String>,
}

#[derive(Debug, Args)]
struct ShowArgs {
    /// Workflow ID [default: $PONTIA_WORKFLOW_ID]
    #[arg(value_name = "WORKFLOW_ID")]
    workflow_id: Option<String>,
}

#[derive(Debug, Args)]
struct EditArgs {
    /// Workflow ID [default: $PONTIA_WORKFLOW_ID]
    #[arg(value_name = "WORKFLOW_ID")]
    workflow_id: Option<String>,
    /// Definition operations as inline JSON, or - to read JSON from stdin
    #[arg(long, value_name = "JSON")]
    steps: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowDefinition {
    title: String,
    cwd: PathBuf,
    nodes: Vec<NodeDefinition>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NodeDefinition {
    id: String,
    phase: String,
    title: String,
    instructions: String,
    execution_profile_id: String,
    #[serde(default)]
    depends_on: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NodeUpdate {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    execution_profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    depends_on: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EditOperations {
    #[serde(default)]
    update_nodes: Vec<NodeUpdate>,
    #[serde(default)]
    add_nodes: Vec<NodeDefinition>,
    #[serde(default)]
    remove_nodes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct EditWorkflowRequest<'a> {
    expected_revision: i64,
    #[serde(flatten)]
    operations: &'a EditOperations,
}

#[derive(Debug, Serialize)]
struct RunWorkflowRequest {
    session_id: String,
    runtime_id: Option<String>,
    workflow_id: String,
    title: String,
    cwd: String,
    nodes: Vec<NodeDefinition>,
}

#[derive(Debug, Deserialize)]
struct RunWorkflowResponse {
    data: RunWorkflowResponseData,
}

#[derive(Debug, Deserialize)]
struct RunWorkflowResponseData {
    workflow_id: String,
}

#[derive(Debug, Deserialize)]
struct WorkflowListResponse {
    data: WorkflowListResponseData,
}

#[derive(Debug, Deserialize)]
struct WorkflowListResponseData {
    workflows: Vec<WorkflowListItem>,
}

#[derive(Debug, Deserialize)]
struct WorkflowListItem {
    workflow_id: String,
    title: String,
    state: String,
    agent_completed_count: usize,
    agent_total_count: usize,
    current_phase_name: Option<String>,
    created_at: String,
}

#[derive(Debug, Deserialize)]
struct WorkflowContextResponse {
    data: WorkflowContextResponseData,
}

#[derive(Debug, Deserialize)]
struct WorkflowContextResponseData {
    context: WorkflowContext,
}

#[derive(Debug, Deserialize)]
struct WorkflowErrorResponse {
    meta: WorkflowErrorMeta,
    error: WorkflowErrorBody,
}

#[derive(Debug, Deserialize)]
struct WorkflowErrorMeta {
    current_revision: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct WorkflowErrorBody {
    code: String,
    message: String,
}

#[derive(Debug, Deserialize)]
struct WorkflowContext {
    workflow: WorkflowContextSummary,
    active_nodes: Vec<WorkflowNodeContext>,
}

#[derive(Debug, Deserialize)]
struct WorkflowContextSummary {
    workflow_id: String,
    title: String,
    state: String,
    initiator_session_id: Option<String>,
    blocked_reason: Option<String>,
    failure_message: Option<String>,
    cancelled_at: Option<String>,
    definition_revision: i64,
    agent_completed_count: usize,
    agent_total_count: usize,
    active_node_ids: Vec<String>,
    nodes: Vec<WorkflowNodeSummary>,
}

#[derive(Debug, Deserialize)]
struct WorkflowNodeSummary {
    id: String,
    node_id: String,
    depends_on: Vec<String>,
    phase: String,
    title: String,
    instructions: String,
    execution_profile_id: Option<String>,
    status: String,
    session_id: Option<String>,
    final_reply: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WorkflowNodeContext {
    id: String,
    #[serde(rename = "node_id")]
    _node_id: String,
    phase: String,
    title: String,
    status: String,
    instructions: String,
}

enum WorkflowApi {
    Local {
        addr: SocketAddr,
        token: Option<String>,
    },
    Bot {
        addr: SocketAddr,
        token: String,
        session_id: String,
    },
}

impl WorkflowApi {
    fn from_env() -> Result<Self, String> {
        use pontia_bot::identity::{TOOL_ADDR_ENV, TOOL_TOKEN_ENV};
        if env::var_os(TOOL_TOKEN_ENV).is_some() {
            let token = env::var(TOOL_TOKEN_ENV).map_err(|_| "Invalid PONTIA_BOT_TOOL_TOKEN")?;
            let addr = env::var(TOOL_ADDR_ENV)
                .map_err(|_| "Missing PONTIA_BOT_API_ADDR")?
                .parse()
                .map_err(|_| "Invalid PONTIA_BOT_API_ADDR")?;
            return Ok(Self::Bot {
                addr,
                token,
                session_id: current_session_id()?,
            });
        }
        let config = AppConfig::from_env().map_err(|error| error.to_string())?;
        Ok(Self::Local {
            addr: local_api_addr(config.bind_addr),
            token: config.external_api_token,
        })
    }

    fn request(
        &self,
        method: reqwest::Method,
        segments: &[&str],
    ) -> Result<reqwest::RequestBuilder, String> {
        let addr = match self {
            Self::Bot { addr, .. } | Self::Local { addr, .. } => addr,
        };
        let mut url =
            reqwest::Url::parse(&format!("http://{addr}/local/")).expect("socket address URL");
        url.path_segments_mut()
            .expect("HTTP URL")
            .pop_if_empty()
            .extend(segments);
        let request = reqwest::Client::new().request(method, url);
        Ok(match self {
            Self::Bot {
                token, session_id, ..
            } => request
                .header(pontia_bot::identity::TOOL_TOKEN_HEADER, token)
                .header(pontia_bot::identity::TOOL_SESSION_HEADER, session_id),
            Self::Local { token, .. } => request.bearer_auth(
                token
                    .as_deref()
                    .ok_or("Pontia local API token is not configured")?,
            ),
        })
    }

    fn operate(&self, workflow_id: &str, action: &str) -> Result<reqwest::RequestBuilder, String> {
        use reqwest::Method;
        self.request(
            if action == "context" {
                Method::GET
            } else {
                Method::POST
            },
            &["workflows", workflow_id, action],
        )
    }
}

pub(crate) async fn run(workflow: WorkflowCommand) -> Result<(), String> {
    let api = WorkflowApi::from_env()?;
    match workflow.command {
        WorkflowCommandKind::Run(args) => run_workflow(&api, args).await,
        WorkflowCommandKind::List(args) => list_workflows(&api, args).await,
        WorkflowCommandKind::Show(args) => show_workflow(&api, args).await,
        WorkflowCommandKind::Send {
            target,
            node,
            message,
        } => {
            let id = workflow_id(target)?;
            let data = crate::command_output::send(
                api.request(
                    reqwest::Method::POST,
                    &["workflows", &id, "nodes", &node, "messages"],
                )?
                .json(&serde_json::json!({"message": message})),
            )
            .await?;
            println!(
                "{}",
                data["delivery"]
                    .as_str()
                    .ok_or("missing Workflow delivery result")?
            );
            Ok(())
        }
        WorkflowCommandKind::Pause(args) => control(&api, args, "pause").await,
        WorkflowCommandKind::Resume(args) => control(&api, args, "resume").await,
        WorkflowCommandKind::Cancel(args) => cancel(&api, args).await,
        WorkflowCommandKind::Edit(args) => edit(&api, args).await,
        WorkflowCommandKind::Block { reason } => block(&api, &reason).await,
    }
}

async fn list_workflows(api: &WorkflowApi, args: ListArgs) -> Result<(), String> {
    let mut query = Vec::new();
    if let Some(bot) = args.bot.as_deref() {
        query.push(("bot_id", bot));
    }
    if let Some(session) = args.session.as_deref() {
        query.push(("session_id", session));
    }
    let response = api
        .request(reqwest::Method::GET, &["workflows"])?
        .query(&query)
        .send()
        .await
        .map_err(|error| format!("failed to list Workflows: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "Workflow list failed with HTTP {status}: {}",
            response.text().await.unwrap_or_default()
        ));
    }
    let response = response
        .json::<WorkflowListResponse>()
        .await
        .map_err(|error| format!("failed to decode Workflow list response: {error}"))?;
    println!("WORKFLOW ID\tTITLE\tSTATE\tPROGRESS\tACTIVE PHASE\tCREATED");
    for workflow in response.data.workflows {
        println!(
            "{}\t{}\t{}\t{}/{}\t{}\t{}",
            workflow.workflow_id,
            workflow
                .title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            workflow.state,
            workflow.agent_completed_count,
            workflow.agent_total_count,
            workflow.current_phase_name.as_deref().unwrap_or("-"),
            workflow.created_at,
        );
    }
    Ok(())
}

async fn run_workflow(api: &WorkflowApi, args: RunArgs) -> Result<(), String> {
    let session_id = current_session_id()?;
    let runtime_id = current_runtime_id();
    let definition: WorkflowDefinition = if args.steps == "-" {
        serde_json::from_reader(std::io::stdin().lock())
    } else {
        serde_json::from_str(&args.steps)
    }
    .map_err(|error| format!("failed to parse Workflow JSON: {error}"))?;
    let cwd = resolve_existing_path(&definition.cwd, "Workflow cwd")?;
    let request = RunWorkflowRequest {
        session_id,
        runtime_id,
        workflow_id: format!("wf_{}", Uuid::now_v7()),
        title: definition.title,
        cwd: cwd.display().to_string(),
        nodes: definition.nodes,
    };
    let response = api
        .request(reqwest::Method::POST, &["workflows"])?
        .json(&request)
        .send()
        .await
        .map_err(|error| format!("failed to run Workflow: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Workflow run failed with HTTP {status}: {body}"));
    }
    let response = response
        .json::<RunWorkflowResponse>()
        .await
        .map_err(|error| format!("failed to decode Workflow run response: {error}"))?;
    println!("{}", response.data.workflow_id);
    Ok(())
}

fn workflow_id(args: ShowArgs) -> Result<String, String> {
    args.workflow_id
        .or_else(|| {
            env::var("PONTIA_WORKFLOW_ID")
                .ok()
                .filter(|id| !id.trim().is_empty())
        })
        .ok_or_else(|| "WORKFLOW_ID is required when PONTIA_WORKFLOW_ID is not set".to_string())
}

async fn show_workflow(api: &WorkflowApi, args: ShowArgs) -> Result<(), String> {
    let id = workflow_id(args)?;
    let context = get_workflow_context(api, &id).await?;
    println!("{}", render_workflow_context(&context));
    Ok(())
}

async fn get_workflow_context(api: &WorkflowApi, id: &str) -> Result<WorkflowContext, String> {
    let response = api
        .operate(id, "context")?
        .send()
        .await
        .map_err(|error| format!("failed to show Workflow: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Workflow show failed with HTTP {status}: {body}"));
    }
    let response = response
        .json::<WorkflowContextResponse>()
        .await
        .map_err(|error| format!("failed to decode Workflow context response: {error}"))?;
    Ok(response.data.context)
}

fn render_workflow_context(context: &WorkflowContext) -> String {
    let workflow = &context.workflow;
    let mut document = format!(
        "# {}\nWorkflow: `{}` | State: {} | Revision: {} | Progress: {}/{}",
        workflow.title,
        workflow.workflow_id,
        workflow.state,
        workflow.definition_revision,
        workflow.agent_completed_count,
        workflow.agent_total_count,
    );
    if let Some(session) = &workflow.initiator_session_id {
        document.push_str(&format!(" | Initiating Session: {session}"));
    }
    if let Some(reason) = &workflow.blocked_reason {
        document.push_str(&format!("\nBlocked: {reason}"));
    }
    if let Some(message) = workflow.failure_message.as_deref() {
        document.push_str(&format!("\nFailure: {message}"));
    }
    if let Some(cancelled_at) = workflow.cancelled_at.as_deref() {
        document.push_str(&format!("\nCancelled at: {cancelled_at}"));
    }
    if !context.active_nodes.is_empty() {
        document.push_str("\n\n## Active nodes");
        for node in &context.active_nodes {
            document.push_str(&format!(
                "\n\n### [{}] {} — {} ({})\n{}",
                node.id,
                node.phase,
                node.title,
                node.status,
                node.instructions.trim()
            ));
        }
    }
    document.push_str("\n\n## Progress");
    for node in &workflow.nodes {
        let marker = match node.status.as_str() {
            "completed" => "✓",
            "failed" => "✗",
            "blocked" => "!",
            "cancelled" => "⊘",
            _ if workflow.active_node_ids.contains(&node.node_id) => "→",
            _ => "·",
        };
        document.push_str(&format!(
            "\n- {marker} [{}] {} — {} ({})",
            node.id, node.phase, node.title, node.status
        ));
        if !node.depends_on.is_empty() {
            document.push_str(&format!(", depends on: {}", node.depends_on.join(", ")));
        }
        if matches!(node.status.as_str(), "running" | "waiting_for_interaction")
            && let Some(session_id) = &node.session_id
        {
            document.push_str(&format!("\n  Session: {session_id}"));
        }
        if let Some(profile) = node.execution_profile_id.as_deref() {
            document.push_str(&format!("\n  Profile: {profile}"));
        }
        document.push_str(&format!(
            "\n  Instructions: {}",
            node.instructions.trim().replace('\n', "\n  ")
        ));
    }
    let outputs: Vec<_> = workflow
        .nodes
        .iter()
        .filter(|node| node.status == "completed" && node.final_reply.is_some())
        .collect();
    if !outputs.is_empty() {
        document.push_str("\n\n## Outputs");
        for node in outputs {
            document.push_str(&format!(
                "\n\n### [{}] {}\n{}",
                node.id,
                node.title,
                node.final_reply.as_deref().expect("filtered final reply")
            ));
        }
    }
    document
}

fn resolve_existing_path(path: &Path, description: &str) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|error| {
        format!(
            "failed to resolve {description} {}: {error}",
            path.display()
        )
    })
}

async fn control(api: &WorkflowApi, args: ShowArgs, action: &str) -> Result<(), String> {
    let id = workflow_id(args)?;
    send_command(api.operate(&id, action)?).await
}

async fn cancel(api: &WorkflowApi, args: ShowArgs) -> Result<(), String> {
    let id = workflow_id(args)?;
    send_command(api.operate(&id, "cancel")?).await?;
    println!("cancelled {id}");
    Ok(())
}

async fn edit(api: &WorkflowApi, args: EditArgs) -> Result<(), String> {
    let id = workflow_id(ShowArgs {
        workflow_id: args.workflow_id,
    })?;
    let operations: EditOperations = if args.steps == "-" {
        serde_json::from_reader(std::io::stdin().lock())
    } else {
        serde_json::from_str(&args.steps)
    }
    .map_err(|error| format!("failed to parse Workflow edit JSON: {error}"))?;
    let revision = get_workflow_context(api, &id)
        .await?
        .workflow
        .definition_revision;
    let response = api
        .request(reqwest::Method::PATCH, &["workflows", &id, "definition"])?
        .json(&EditWorkflowRequest {
            expected_revision: revision,
            operations: &operations,
        })
        .send()
        .await
        .map_err(|error| format!("failed to edit Workflow: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let error: WorkflowErrorResponse = serde_json::from_str(&body)
            .map_err(|decode| format!("failed to decode Workflow edit error response: {decode}"))?;
        if error.error.code == "revision_conflict" {
            let current = error.meta.current_revision.ok_or_else(|| {
                "Workflow revision conflict response is missing current_revision".to_string()
            })?;
            return Err(format!(
                "Workflow definition is now at revision {current}; run `pontia workflow show {id}` and retry with updated operations"
            ));
        }
        return Err(format!(
            "Workflow edit failed with HTTP {status} ({}): {}",
            error.error.code, error.error.message
        ));
    }
    println!("edited {id}");
    Ok(())
}

async fn block(api: &WorkflowApi, reason: &str) -> Result<(), String> {
    let session_id = current_session_id()?;
    if matches!(api, WorkflowApi::Bot { .. }) {
        return Err("Run this command inside the Workflow Agent Node Session".into());
    }
    send_command(
        api.request(reqwest::Method::POST, &["workflows", "block"])?
            .json(
                &serde_json::json!({"session_id": session_id, "runtime_id":current_runtime_id(), "reason":reason}),
            ),
    )
    .await
}

async fn send_command(request: reqwest::RequestBuilder) -> Result<(), String> {
    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "Workflow command failed with HTTP {status}: {}",
            response.text().await.unwrap_or_default()
        ));
    }
    Ok(())
}

fn local_api_addr(bind_addr: SocketAddr) -> SocketAddr {
    let ip = if bind_addr.ip().is_unspecified() {
        match bind_addr.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        }
    } else {
        bind_addr.ip()
    };
    SocketAddr::new(ip, bind_addr.port())
}

fn current_session_id() -> Result<String, String> {
    env::var("PONTIA_SESSION_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| "Missing PONTIA_SESSION_ID; run this command inside a Pontia Session".into())
}

fn current_runtime_id() -> Option<String> {
    env::var("PONTIA_RUNTIME_INSTANCE_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
}
