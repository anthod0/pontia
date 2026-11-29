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
Start a Workflow from a Pontia Session. Report a blocking problem from its Agent Node Session.

For Workflows, see https://pontia.dev/docs/workflows.md";

const RUN_HELP: &str = r#"Prints the Workflow ID. Paths are relative to the current directory.

Example:
  pontia workflow run --steps - <<'JSON'
  {
    "title": "Implement search",
    "cwd": ".",
    "nodes": [{
      "phase": "Build",
      "title": "Implement",
      "instructions": "Implement and verify the requirements.",
      "execution_profile_id": "coder"
    }]
  }
JSON

For the definition format, see https://pontia.dev/docs/workflows.md#create-a-definition"#;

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
    /// Show the Workflow context and current Node as Markdown
    Show(ShowArgs),
    /// Pause a Workflow
    Pause(ShowArgs),
    /// Resume a Workflow
    Resume(ShowArgs),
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
struct ShowArgs {
    /// Workflow ID [default: $PONTIA_WORKFLOW_ID]
    #[arg(value_name = "WORKFLOW_ID")]
    workflow_id: Option<String>,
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
    phase: String,
    title: String,
    instructions: String,
    execution_profile_id: String,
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
struct WorkflowContextResponse {
    data: WorkflowContextResponseData,
}

#[derive(Debug, Deserialize)]
struct WorkflowContextResponseData {
    context: WorkflowContext,
}

#[derive(Debug, Deserialize)]
struct WorkflowContext {
    workflow: WorkflowContextSummary,
    current_node: WorkflowNodeContext,
}

#[derive(Debug, Deserialize)]
struct WorkflowContextSummary {
    workflow_id: String,
    title: String,
    state: String,
    initiator_session_id: String,
    blocked_reason: Option<String>,
    failure_message: Option<String>,
    agent_completed_count: usize,
    agent_total_count: usize,
    current_node_id: Option<String>,
    nodes: Vec<WorkflowNodeSummary>,
}

#[derive(Debug, Deserialize)]
struct WorkflowNodeSummary {
    node_id: String,
    phase: String,
    title: String,
    status: String,
    final_reply: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WorkflowNodeContext {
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
        let (addr, base) = match self {
            Self::Bot { addr, .. } => (addr, "bot/workflow"),
            Self::Local { addr, .. } => (addr, ""),
        };
        let mut url = reqwest::Url::parse(&format!("http://{addr}/api/v1/{base}"))
            .expect("socket address URL");
        url.path_segments_mut()
            .expect("HTTP URL")
            .pop_if_empty()
            .extend(segments);
        let request = reqwest::Client::new().request(method, url);
        Ok(match self {
            Self::Bot { token, .. } => {
                request.header(pontia_bot::identity::TOOL_TOKEN_HEADER, token)
            }
            Self::Local { token, .. } => request.bearer_auth(
                token
                    .as_deref()
                    .ok_or("Pontia local API token is not configured")?,
            ),
        })
    }

    fn operate(&self, workflow_id: &str, action: &str) -> Result<reqwest::RequestBuilder, String> {
        use reqwest::Method;
        match self {
            Self::Bot { session_id, .. } => Ok(self
                .request(Method::POST, &[workflow_id, action])?
                .json(&serde_json::json!({"session_id": session_id}))),
            Self::Local { .. } => self.request(
                if action == "context" {
                    Method::GET
                } else {
                    Method::POST
                },
                &["workflows", workflow_id, action],
            ),
        }
    }
}

pub(crate) async fn run(workflow: WorkflowCommand) -> Result<(), String> {
    let api = WorkflowApi::from_env()?;
    match workflow.command {
        WorkflowCommandKind::Run(args) => run_workflow(&api, args).await,
        WorkflowCommandKind::Show(args) => show_workflow(&api, args).await,
        WorkflowCommandKind::Pause(args) => control(&api, args, "pause").await,
        WorkflowCommandKind::Resume(args) => control(&api, args, "resume").await,
        WorkflowCommandKind::Block { reason } => block(&api, &reason).await,
    }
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
    let path = match api {
        WorkflowApi::Bot { .. } => "run",
        WorkflowApi::Local { .. } => "workflows",
    };
    let response = api
        .request(reqwest::Method::POST, &[path])?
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
    let response = api
        .operate(&id, "context")?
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
    println!("{}", render_workflow_context(&response.data.context));
    Ok(())
}

fn render_workflow_context(context: &WorkflowContext) -> String {
    let workflow = &context.workflow;
    let current = workflow
        .current_node_id
        .as_deref()
        .and_then(|id| workflow.nodes.iter().find(|node| node.node_id == id));
    let mut document = format!(
        "# {}\nWorkflow: `{}` | State: {} | Progress: {}/{} | Initiating Session: {}",
        workflow.title,
        workflow.workflow_id,
        workflow.state,
        workflow.agent_completed_count,
        workflow.agent_total_count,
        workflow.initiator_session_id,
    );
    if let Some(reason) = &workflow.blocked_reason {
        document.push_str(&format!("\nBlocked: {reason}"));
    }
    if let Some(message) = workflow.failure_message.as_deref() {
        document.push_str(&format!("\nFailure: {message}"));
    }
    if let Some(node) = current {
        document.push_str(&format!(
            "\n\n## Current node: {} — {}\nStatus: {}",
            node.phase, node.title, node.status
        ));
    }
    document.push_str("\n\n### Instructions\n");
    document.push_str(context.current_node.instructions.trim());
    if let Some((title, reply)) = workflow
        .nodes
        .iter()
        .rev()
        .find_map(|node| node.final_reply.as_ref().map(|reply| (&node.title, reply)))
    {
        document.push_str(&format!("\n\n### Latest result — {title}\n{reply}"));
    }
    document.push_str("\n\n## Progress");
    for node in &workflow.nodes {
        let marker = if workflow.current_node_id.as_deref() == Some(node.node_id.as_str()) {
            "→"
        } else {
            match node.status.as_str() {
                "completed" => "✓",
                "failed" => "✗",
                _ => "·",
            }
        };
        document.push_str(&format!(
            "\n- {marker} {} — {} ({})",
            node.phase, node.title, node.status
        ));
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

async fn block(api: &WorkflowApi, reason: &str) -> Result<(), String> {
    let session_id = current_session_id()?;
    if matches!(api, WorkflowApi::Bot { .. }) {
        return Err("Run this command inside the Workflow Agent Node Session".into());
    }
    send_command(
        api.request(reqwest::Method::POST, &["workflow", "block"])?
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
