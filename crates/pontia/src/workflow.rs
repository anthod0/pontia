use std::{
    env, fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
};

use clap::{Args, Subcommand};
use pontia_config::AppConfig;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const WORKFLOW_HELP: &str = "\
Requires a running service.
Start a Workflow from a Pontia Session. Submit output or report a blocking problem from its Agent Node Session.

For Workflows, see https://pontia.dev/docs/workflows.md";

const RUN_HELP: &str = "\
Prints the Workflow ID. Paths are relative to the definition file.

Example definition:
  title = \"Implement search\"
  cwd = \".\"

  [[handoffs]]
  name = \"requirements.md\"
  source = \"./requirements.md\"

  [[nodes]]
  phase = \"Build\"
  title = \"Implement\"
  instructions = \"Implement and verify the requirements.\"
  execution_profile_id = \"coder\"
  inputs = [\"requirements.md\"]
  output = \"result.md\"

For the definition format, see https://pontia.dev/docs/workflows.md#create-a-definition";

#[derive(Debug, Args)]
#[command(after_help = WORKFLOW_HELP)]
pub(crate) struct WorkflowCommand {
    #[command(subcommand)]
    command: WorkflowCommandKind,
}

#[derive(Debug, Subcommand)]
enum WorkflowCommandKind {
    /// Start a Workflow from a TOML definition
    #[command(after_help = RUN_HELP)]
    Run(RunArgs),
    /// Show the Workflow context and current Node as Markdown
    Show(ShowArgs),
    /// Pause a Workflow
    Pause(ShowArgs),
    /// Resume a Workflow
    Resume(ShowArgs),
    /// Submit the current Agent Node's output
    Submit,
    /// Report a blocking problem to the initiating Session
    Terminate,
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Workflow definition TOML file
    #[arg(value_name = "WORKFLOW_FILE")]
    workflow_file: PathBuf,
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
    #[serde(default)]
    handoffs: Vec<HandoffDefinition>,
    nodes: Vec<NodeDefinition>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffDefinition {
    name: String,
    source: PathBuf,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NodeDefinition {
    phase: String,
    title: String,
    instructions: String,
    #[serde(default)]
    inputs: Vec<String>,
    output: String,
    execution_profile_id: String,
}

#[derive(Debug, Serialize)]
struct RunWorkflowRequest {
    session_id: String,
    runtime_id: Option<String>,
    workflow_id: String,
    title: String,
    cwd: String,
    handoffs: Vec<InitialHandoff>,
    nodes: Vec<NodeDefinition>,
}

#[derive(Debug, Serialize)]
struct InitialHandoff {
    name: String,
    content: String,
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
    termination_reason: Option<String>,
    failure_message: Option<String>,
    agent_submitted_count: usize,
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
}

#[derive(Debug, Deserialize)]
struct WorkflowNodeContext {
    instructions: String,
    inputs: Vec<WorkflowInput>,
    output: String,
}

#[derive(Debug, Deserialize)]
struct WorkflowInput {
    name: String,
    content: Option<String>,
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
        WorkflowCommandKind::Submit => node_command(&api, "submissions").await,
        WorkflowCommandKind::Terminate => node_command(&api, "terminate").await,
    }
}

async fn run_workflow(api: &WorkflowApi, args: RunArgs) -> Result<(), String> {
    let session_id = current_session_id()?;
    let runtime_id = current_runtime_id();
    let definition_path = args.workflow_file.canonicalize().map_err(|error| {
        format!(
            "failed to resolve Workflow file {}: {error}",
            args.workflow_file.display()
        )
    })?;
    let definition_dir = definition_path.parent().ok_or_else(|| {
        format!(
            "Workflow file {} has no parent directory",
            definition_path.display()
        )
    })?;
    let source = fs::read_to_string(&definition_path).map_err(|error| {
        format!(
            "failed to read UTF-8 Workflow file {}: {error}",
            definition_path.display()
        )
    })?;
    let definition: WorkflowDefinition = toml::from_str(&source).map_err(|error| {
        format!(
            "failed to parse Workflow file {}: {error}",
            definition_path.display()
        )
    })?;
    let cwd = resolve_existing_path(definition_dir, &definition.cwd, "Workflow cwd")?;
    let handoffs = definition
        .handoffs
        .into_iter()
        .map(|handoff| {
            let source = resolve_existing_path(definition_dir, &handoff.source, "Handoff source")?;
            let content = fs::read_to_string(&source).map_err(|error| {
                format!(
                    "failed to read UTF-8 Handoff source {}: {error}",
                    source.display()
                )
            })?;
            Ok(InitialHandoff {
                name: handoff.name,
                content,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let request = RunWorkflowRequest {
        session_id,
        runtime_id,
        workflow_id: format!("wf_{}", Uuid::now_v7()),
        title: definition.title,
        cwd: cwd.display().to_string(),
        handoffs,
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
        workflow.agent_submitted_count,
        workflow.agent_total_count,
        workflow.initiator_session_id,
    );
    if let Some(reason) = &workflow.termination_reason {
        document.push_str(&format!("\nTermination reason: {reason}"));
    }
    if let Some(message) = workflow.failure_message.as_deref() {
        document.push_str(&format!("\nFailure: {message}"));
    }
    if let Some(node) = current {
        document.push_str(&format!(
            "\n\n## Current node: {} — {}\nStatus: {} | Output: `{}`",
            node.phase, node.title, node.status, context.current_node.output
        ));
    }
    document.push_str("\n\n### Instructions\n");
    document.push_str(context.current_node.instructions.trim());
    document.push_str("\n\n### Inputs");
    if context.current_node.inputs.is_empty() {
        document.push_str("\nNone.");
    } else {
        for input in &context.current_node.inputs {
            document.push_str(&format!("\n\n#### `{}`\n", input.name));
            document.push_str(input.content.as_deref().unwrap_or("Unavailable.").trim());
        }
    }
    document.push_str("\n\n## Progress");
    for node in &workflow.nodes {
        let marker = if workflow.current_node_id.as_deref() == Some(node.node_id.as_str()) {
            "→"
        } else {
            match node.status.as_str() {
                "submitted" => "✓",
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

fn resolve_existing_path(base: &Path, path: &Path, description: &str) -> Result<PathBuf, String> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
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

async fn node_command(api: &WorkflowApi, command: &str) -> Result<(), String> {
    let session_id = current_session_id()?;
    if matches!(api, WorkflowApi::Bot { .. }) {
        return Err("Run this command inside the Workflow Agent Node Session".into());
    }
    send_command(
        api.request(reqwest::Method::POST, &["workflow", command])?
            .json(
                &serde_json::json!({"session_id": session_id, "runtime_id":current_runtime_id()}),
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
