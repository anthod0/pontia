use std::{env, num::NonZeroU32};

use clap::{Args, Subcommand};
use pontia_config::AppConfig;
use pontia_schedule::{
    CreateSchedule, DeliveryTargetKind, OverlapPolicy, ScheduleKind, ScheduleRow, ScheduleRunRow,
    ScheduleRunView, ScheduleView, UpdateSchedule, WorkflowSpec,
};
use reqwest::{Client, Method, RequestBuilder, Url};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Debug, Args)]
pub(crate) struct ScheduleCommand {
    #[command(subcommand)]
    command: Action,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Create a cron schedule delivering to the current Bot or Session
    Create {
        #[arg(long)]
        cron: String,
        #[arg(long, required_unless_present = "steps")]
        profile: Option<String>,
        #[arg(long)]
        workspace: String,
        #[arg(long, required_unless_present = "steps")]
        prompt: Option<String>,
        /// JSON with title and nodes. One node schedules a Session, multiple nodes a Workflow. Use - for stdin
        #[arg(long, value_name = "JSON|-", conflicts_with_all = ["profile", "prompt"])]
        steps: Option<String>,
        /// Overlap policy (skip, allow, cancel-previous)
        #[arg(long, value_parser = parse_overlap)]
        overlap: Option<OverlapPolicy>,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        topic_id: Option<String>,
    },
    /// List all schedules
    List {
        #[arg(long)]
        topic_id: Option<String>,
    },
    /// Show configuration and the next and last runs
    Show { id: String },
    /// Change configuration for future runs
    Update {
        id: String,
        #[command(flatten)]
        fields: UpdateFields,
    },
    /// Enable automatic runs
    Enable { id: String },
    /// Disable automatic runs
    Disable { id: String },
    /// Trigger a run immediately
    Run {
        id: String,
        /// Bypass the overlap policy for this run
        #[arg(long)]
        force: bool,
    },
    /// List recent runs
    Runs {
        id: String,
        #[arg(long, default_value = "20")]
        limit: NonZeroU32,
    },
    /// Delete the schedule and its run history
    Delete { id: String },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = true)]
struct UpdateFields {
    /// Transfer to this Bot's main chat, or to --topic-id within this Bot
    #[arg(long)]
    bot_id: Option<String>,
    /// Deliver to this open Topic of the selected Bot
    #[arg(long, requires = "bot_id")]
    topic_id: Option<String>,
    #[arg(long)]
    cron: Option<String>,
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    prompt: Option<String>,
    /// Replace the workflow definition (title and nodes). Use - to read JSON from stdin
    #[arg(long, value_name = "JSON|-", conflicts_with_all = ["profile", "prompt"])]
    steps: Option<String>,
    /// Overlap policy (skip, allow, cancel-previous)
    #[arg(long, value_parser = parse_overlap)]
    overlap: Option<OverlapPolicy>,
}

fn policy_name(policy: OverlapPolicy) -> &'static str {
    match policy {
        OverlapPolicy::Allow => "allow",
        OverlapPolicy::Skip => "skip",
        OverlapPolicy::CancelPrevious => "cancel-previous",
    }
}

fn parse_overlap(value: &str) -> Result<OverlapPolicy, String> {
    [
        OverlapPolicy::Skip,
        OverlapPolicy::Allow,
        OverlapPolicy::CancelPrevious,
    ]
    .into_iter()
    .find(|policy| policy_name(*policy) == value)
    .ok_or_else(|| "expected skip, allow or cancel-previous".into())
}

fn read_steps(steps: String) -> Result<WorkflowSpec, String> {
    if steps == "-" {
        serde_json::from_reader(std::io::stdin().lock())
    } else {
        serde_json::from_str(&steps)
    }
    .map_err(|e| format!("Invalid workflow steps: {e}"))
}

fn delivery_target(
    get: impl Fn(&str) -> Option<String>,
) -> Result<(DeliveryTargetKind, String), String> {
    [
        (DeliveryTargetKind::Bot, "PONTIA_BOT_ID"),
        (DeliveryTargetKind::Session, "PONTIA_SESSION_ID"),
    ]
    .into_iter()
    .find_map(|(kind, key)| {
        let id = get(key)?.trim().to_owned();
        (!id.is_empty()).then_some((kind, id))
    })
    .ok_or_else(|| "Creating a schedule requires PONTIA_BOT_ID or PONTIA_SESSION_ID".into())
}

async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, String> {
    let response = request
        .send()
        .await
        .map_err(|e| format!("Schedule request failed: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        let error = response
            .json::<serde_json::Value>()
            .await
            .map_err(|e| format!("{status}: {e}"))?;
        return Err(format!(
            "{status}: {}",
            error["error"]["message"]
                .as_str()
                .unwrap_or("Schedule request failed")
        ));
    }
    #[derive(Deserialize)]
    struct Reply<T> {
        data: T,
    }
    response
        .json::<Reply<T>>()
        .await
        .map(|reply| reply.data)
        .map_err(|e| e.to_string())
}

fn enabled(value: bool) -> &'static str {
    if value { "enabled" } else { "disabled" }
}

fn target(row: &ScheduleRow) -> String {
    let kind = match row.delivery_target_kind {
        DeliveryTargetKind::Bot => "bot",
        DeliveryTargetKind::Session => "session",
    };
    if let Some(topic) = &row.delivery_topic_id {
        return format!("bot:{} / topic:{topic}", row.delivery_target_id);
    }
    format!("{kind}:{}", row.delivery_target_id)
}

fn summary(row: &ScheduleRow) -> String {
    let kind = match row.kind {
        ScheduleKind::Session => "session",
        ScheduleKind::Workflow => "workflow",
    };
    let mut summary = format!(
        "kind={kind}  overlap_policy={}",
        policy_name(row.overlap_policy)
    );
    if let Some(spec) = &row.workflow_spec {
        let nodes = spec
            .nodes
            .iter()
            .map(|node| {
                if node.depends_on.is_empty() {
                    node.id.clone()
                } else {
                    format!("{} <- {}", node.id, node.depends_on.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        summary.push_str(&format!("  {}  [{nodes}]", spec.title));
    }
    summary
}

fn run_target(
    session: Option<String>,
    workflow: Option<String>,
    skipped: Option<String>,
) -> Result<String, String> {
    match (session, workflow, skipped) {
        (Some(id), None, None) => Ok(format!("session_id={id}")),
        (None, Some(id), None) => Ok(format!("workflow_id={id}")),
        (None, None, Some(reason)) => Ok(format!("skipped ({reason})")),
        _ => Err("Schedule run must have exactly one outcome".into()),
    }
}

fn request(method: Method, segments: &[&str]) -> Result<RequestBuilder, String> {
    let config = AppConfig::from_env().map_err(|e| e.to_string())?;
    let (addr, token) = crate::command_output::local_credentials(&config)?;
    let mut url =
        Url::parse(&format!("http://{}/local/schedules", addr)).map_err(|e| e.to_string())?;
    url.path_segments_mut().expect("HTTP URL").extend(segments);
    Ok(Client::new().request(method, url).bearer_auth(token))
}

pub(crate) async fn run(command: ScheduleCommand) -> Result<(), String> {
    match command.command {
        Action::Create {
            cron,
            profile,
            workspace,
            prompt,
            disabled,
            steps,
            topic_id,
            overlap,
        } => {
            let (delivery_target_kind, delivery_target_id) =
                delivery_target(|key| env::var(key).ok())?;
            let mut body = CreateSchedule {
                kind: ScheduleKind::Session,
                workflow_spec: None,
                overlap_policy: overlap,
                disabled,
                cron_expr: cron,
                profile_id: profile,
                workspace_id: workspace,
                prompt,
                delivery_topic_id: topic_id.or_else(|| env::var("PONTIA_BOT_TOPIC_ID").ok()),
                delivery_target_kind,
                delivery_target_id,
            };
            if let Some(steps) = steps {
                body = body
                    .with_steps(read_steps(steps)?)
                    .map_err(|e| e.to_string())?;
            }
            let id: String = send(request(Method::POST, &[])?.json(&body)).await?;
            println!("{id}");
        }
        Action::List { topic_id } => {
            let rows: Vec<ScheduleRow> =
                send(request(Method::GET, &[])?.query(&[("topic_id", topic_id)])).await?;
            for row in rows {
                println!(
                    "{}  {}  {}  {}  {}",
                    row.schedule_id,
                    enabled(row.enabled),
                    row.cron_expr,
                    target(&row),
                    summary(&row)
                );
            }
        }
        Action::Show { id } => {
            let view: ScheduleView = send(request(Method::GET, &[&id])?).await?;
            let row = view.schedule;
            let last = match view.last_run {
                Some(run) => format!(
                    "{}  {}  {}",
                    run.scheduled_for,
                    run.run_id,
                    run_target(run.session_id, run.workflow_id, run.skip_reason)?
                ),
                None => "-".to_owned(),
            };
            println!(
                "Schedule   {} ({})\n           {}\nCron       {}\nProfile    {}\nWorkspace  {}\nPrompt     {}\nTarget     {}\nNext       {}\nLast       {}",
                row.schedule_id,
                enabled(row.enabled),
                summary(&row),
                row.cron_expr,
                row.profile_id.as_deref().unwrap_or("-"),
                row.workspace_id,
                row.prompt.as_deref().unwrap_or("-"),
                target(&row),
                view.next_run_at.as_deref().unwrap_or("-"),
                last
            );
        }
        Action::Update { id, fields } => {
            let body = UpdateSchedule {
                destination: fields.bot_id.map(|bot_id| pontia_schedule::BotDestination {
                    bot_id,
                    topic_id: fields.topic_id,
                }),
                cron_expr: fields.cron,
                profile_id: fields.profile,
                workspace_id: fields.workspace,
                prompt: fields.prompt,
                workflow_spec: fields.steps.map(read_steps).transpose()?,
                overlap_policy: fields.overlap,
                kind: None,
            };
            let id: String = send(request(Method::PATCH, &[&id])?.json(&body)).await?;
            println!("{id}");
        }
        Action::Enable { id } => {
            let id: String = send(request(Method::POST, &[&id, "enable"])?).await?;
            println!("{id} enabled");
        }
        Action::Disable { id } => {
            let id: String = send(request(Method::POST, &[&id, "disable"])?).await?;
            println!("{id} disabled");
        }
        Action::Run { id, force } => {
            let run: ScheduleRunRow =
                send(request(Method::POST, &[&id, "run"])?.query(&[("force", force)])).await?;
            println!(
                "run_id={}  {}",
                run.run_id,
                run_target(run.session_id, run.workflow_id, run.skip_reason)?
            );
        }
        Action::Runs { id, limit } => {
            let runs: Vec<ScheduleRunView> =
                send(request(Method::GET, &[&id, "runs"])?.query(&[("limit", limit)])).await?;
            for run in runs {
                println!(
                    "{}  {}  {}  {}",
                    run.run_id,
                    run.scheduled_for,
                    run_target(run.session_id, run.workflow_id, run.skip_reason)?,
                    run.workflow_progress
                        .map(|p| format!("{} ({}/{})", p.state, p.completed, p.total))
                        .or(run.session_state)
                        .unwrap_or_default()
                );
            }
        }
        Action::Delete { id } => send::<()>(request(Method::DELETE, &[&id])?).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cli;
    use clap::Parser;

    #[test]
    fn parse_schedule_commands() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(
                ["pontia", "schedule"]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
        };
        let create = [
            "create",
            "--cron",
            "* * * * *",
            "--profile",
            "p",
            "--workspace",
            "w",
            "--prompt",
            "task",
        ];
        assert!(parse(&create).is_ok());
        let workflow = [
            "create",
            "--cron",
            "* * * * *",
            "--workspace",
            "w",
            "--steps",
            "-",
        ];
        assert!(parse(&workflow).is_ok());
        for flag in ["--profile", "--prompt"] {
            assert!(parse(&[&workflow[..], &[flag, "x"]].concat()).is_err());
            assert!(parse(&["update", "sch", "--steps", "{}", flag, "x"]).is_err());
        }
        assert!(parse(&workflow[..5]).is_err());
        assert!(parse(&[&workflow[..5], &["--prompt", "task"]].concat()).is_err());
        for policy in ["skip", "allow", "cancel-previous"] {
            assert!(parse(&[&workflow[..], &["--overlap", policy]].concat()).is_ok());
            assert!(parse(&["update", "sch", "--steps", "{}", "--overlap", policy]).is_ok());
        }
        assert!(parse(&["update", "sch", "--overlap", "unknown"]).is_err());
        assert!(parse(&["run", "sch", "--force"]).is_ok());
        assert!(parse(&["update", "sch", "--prompt", "task", "--profile", "p"]).is_ok());
        assert!(parse(&["update", "sch"]).is_err());
        assert!(parse(&["update", "sch", "--bot-id", "b"]).is_ok());
        assert!(parse(&["update", "sch", "--bot-id", "b", "--topic-id", "t"]).is_ok());
        assert!(parse(&["update", "sch", "--topic-id", "t"]).is_err());
        assert!(parse(&[&create[..], &["--bot-id", "b"]].concat()).is_err());
        for flag in ["--once", "--target", "--session-id"] {
            assert!(parse(&[&create[..], &[flag, "x"]].concat()).is_err());
            assert!(parse(&["update", "sch", "--prompt", "task", flag, "x"]).is_err());
        }
        assert!(parse(&["list"]).is_ok());
        for action in ["show", "enable", "disable", "run", "runs", "delete"] {
            assert!(parse(&[action, "sch"]).is_ok());
        }
        assert!(parse(&["runs", "sch", "--limit", "1"]).is_ok());
        assert!(parse(&["runs", "sch", "--limit", "0"]).is_err());
    }

    #[test]
    fn resolve_target_from_environment_values() {
        for (bot, session, expected) in [
            (Some("bot"), None, Some((DeliveryTargetKind::Bot, "bot"))),
            (
                Some("bot"),
                Some("session"),
                Some((DeliveryTargetKind::Bot, "bot")),
            ),
            (
                None,
                Some("session"),
                Some((DeliveryTargetKind::Session, "session")),
            ),
            (
                Some(" "),
                Some("session"),
                Some((DeliveryTargetKind::Session, "session")),
            ),
            (None, None, None),
            (Some(" "), Some(" "), None),
        ] {
            assert_eq!(
                delivery_target(|key| match key {
                    "PONTIA_BOT_ID" => bot.map(String::from),
                    "PONTIA_SESSION_ID" => session.map(String::from),
                    _ => None,
                })
                .ok(),
                expected.map(|(kind, id)| (kind, id.to_owned()))
            );
        }
    }
}
