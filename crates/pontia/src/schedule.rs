use std::{env, num::NonZeroU32};

use clap::{Args, Subcommand};
use pontia::lifecycle::local_health_addr;
use pontia_config::AppConfig;
use pontia_schedule::{
    CreateSchedule, DeliveryTargetKind, ScheduleRow, ScheduleRunRow, ScheduleRunView, ScheduleView,
    UpdateSchedule,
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
        #[arg(long)]
        profile: String,
        #[arg(long)]
        workspace: String,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        disabled: bool,
    },
    /// List all schedules
    List,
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
    Run { id: String },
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
    #[arg(long)]
    cron: Option<String>,
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    prompt: Option<String>,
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
    format!("{kind}:{}", row.delivery_target_id)
}

fn request(method: Method, segments: &[&str]) -> Result<RequestBuilder, String> {
    let config = AppConfig::from_env().map_err(|e| e.to_string())?;
    let token = config
        .external_api_token
        .filter(|t| !t.trim().is_empty())
        .ok_or("Local API token is not configured")?;
    let mut url = Url::parse(&format!(
        "http://{}/local/schedules",
        local_health_addr(config.bind_addr)
    ))
    .map_err(|e| e.to_string())?;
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
        } => {
            let (delivery_target_kind, delivery_target_id) =
                delivery_target(|key| env::var(key).ok())?;
            let body = CreateSchedule {
                kind: Default::default(),
                workflow_spec: None,
                overlap_policy: None,
                disabled,
                cron_expr: cron,
                profile_id: Some(profile),
                workspace_id: workspace,
                prompt: Some(prompt),
                delivery_target_kind,
                delivery_target_id,
            };
            let id: String = send(request(Method::POST, &[])?.json(&body)).await?;
            println!("{id}");
        }
        Action::List => {
            let rows: Vec<ScheduleRow> = send(request(Method::GET, &[])?).await?;
            for row in rows {
                println!(
                    "{}  {}  {}  {}",
                    row.schedule_id,
                    enabled(row.enabled),
                    row.cron_expr,
                    target(&row)
                );
            }
        }
        Action::Show { id } => {
            let view: ScheduleView = send(request(Method::GET, &[&id])?).await?;
            let row = view.schedule;
            let last = view.last_run.map(|run| {
                format!(
                    "{}  {}  {}",
                    run.scheduled_for,
                    run.run_id,
                    run.session_id
                        .or(run.workflow_id)
                        .or(run.skip_reason)
                        .unwrap_or_default()
                )
            });
            println!(
                "Schedule   {} ({})\nCron       {}\nProfile    {}\nWorkspace  {}\nPrompt     {}\nTarget     {}\nNext       {}\nLast       {}",
                row.schedule_id,
                enabled(row.enabled),
                row.cron_expr,
                row.profile_id.as_deref().unwrap_or("-"),
                row.workspace_id,
                row.prompt.as_deref().unwrap_or("-"),
                target(&row),
                view.next_run_at.as_deref().unwrap_or("-"),
                last.as_deref().unwrap_or("-")
            );
        }
        Action::Update { id, fields } => {
            let body = UpdateSchedule {
                cron_expr: fields.cron,
                profile_id: fields.profile,
                workspace_id: fields.workspace,
                prompt: fields.prompt,
                ..Default::default()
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
        Action::Run { id } => {
            let run: ScheduleRunRow = send(request(Method::POST, &[&id, "run"])?).await?;
            println!(
                "{}  {}",
                run.run_id,
                run.session_id
                    .or(run.workflow_id)
                    .or(run.skip_reason)
                    .unwrap_or_default()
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
                    run.session_id
                        .or(run.workflow_id)
                        .or(run.skip_reason)
                        .unwrap_or_default(),
                    run.session_state.as_deref().unwrap_or("")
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
        assert!(parse(&["update", "sch", "--prompt", "task", "--profile", "p"]).is_ok());
        assert!(parse(&["update", "sch"]).is_err());
        for flag in ["--once", "--target", "--bot-id", "--session-id"] {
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
