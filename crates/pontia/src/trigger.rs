use crate::command_output::{local_credentials, print_data, send, send_optional};
use clap::{Args, Subcommand};
use pontia_config::AppConfig;
use pontia_trigger::ActionConfig;
use reqwest::{Client, Method, Url};
use serde_json::{Value, json};
use std::{env, num::NonZeroU32};

#[derive(Debug, Args)]
pub(crate) struct TriggerCommand {
    #[command(subcommand)]
    command: Action,
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Monitor host CPU, memory or disk usage
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, value_parser = ["system-load"], default_value = "system-load")]
        source: String,
        #[command(flatten)]
        fields: Fields,
        #[arg(long)]
        notify_on_recovery: bool,
        #[arg(long)]
        disabled: bool,
    },
    /// List visible triggers
    List {
        #[arg(long)]
        topic_id: Option<String>,
        #[arg(long, value_parser = ["system-load"])]
        source: Option<String>,
    },
    /// Show the rule and latest sample
    Show {
        id: String,
    },
    /// Edit a rule or transfer its notifications
    Update {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        fields: Fields,
        #[arg(long, action = clap::ArgAction::Set)]
        notify_on_recovery: Option<bool>,
        #[arg(long)]
        enable: bool,
    },
    Enable {
        id: String,
    },
    Disable {
        id: String,
    },
    /// Preview a notification without sending it
    Test {
        id: String,
        /// Deliver a real test notification
        #[arg(long)]
        send: bool,
    },
    /// Show recent events, newest first
    Events {
        id: String,
        #[arg(long, default_value = "20")]
        limit: NonZeroU32,
    },
    /// Delete the trigger and its event history
    Delete {
        id: String,
    },
}

#[derive(Debug, Args)]
struct Fields {
    #[arg(long, value_parser = percent)]
    cpu: Option<f64>,
    #[arg(long, value_parser = percent)]
    memory: Option<f64>,
    #[arg(long, value_parser = percent)]
    disk: Option<f64>,
    #[arg(long)]
    disk_path: Option<String>,
    #[arg(long = "match", value_parser = ["any", "all"])]
    match_mode: Option<String>,
    #[arg(long)]
    sustain: Option<u32>,
    #[arg(long)]
    interval: Option<u32>,
    #[arg(long)]
    cooldown: Option<u32>,
    #[arg(long)]
    note: Option<String>,
    #[arg(long, conflicts_with = "session_id")]
    bot_id: Option<String>,
    #[arg(long, conflicts_with = "session_id")]
    topic_id: Option<String>,
    #[arg(long)]
    session_id: Option<String>,
}

fn percent(raw: &str) -> Result<f64, String> {
    raw.parse::<f64>()
        .ok()
        .filter(|v| *v > 0. && *v <= 100.)
        .ok_or_else(|| "expected a percentage greater than 0 and at most 100".into())
}

impl Fields {
    fn apply(self, data: &mut Value, create: bool, recovery: Option<bool>) -> Result<(), String> {
        let mut config = json!({
            "cpu_percent": self.cpu,
            "memory_percent": self.memory,
            "disk_percent": self.disk,
            "disk_path": self.disk_path,
            "match_mode": self.match_mode,
            "sustain_sec": self.sustain,
            "notify_on_recovery": recovery,
        });
        let config_fields = config.as_object_mut().unwrap();
        config_fields.retain(|_, v| !v.is_null());
        if create || !config_fields.is_empty() {
            data["source_config"] = config
        }
        if let Some(note) = self.note {
            data["action_config"] = json!(ActionConfig { note: Some(note) })
        }
        if let Some(interval) = self.interval {
            data["poll_interval_sec"] = json!(interval)
        }
        if let Some(cooldown) = self.cooldown {
            data["cooldown_sec"] = json!(cooldown)
        }
        if !create && self.bot_id.is_none() && self.session_id.is_none() && self.topic_id.is_none()
        {
            return Ok(());
        }
        let infer = env::var_os("PONTIA_SESSION_TOKEN").is_some()
            && self.session_id.is_none()
            && self.bot_id.is_none();
        let inferred = |key: &str| {
            if infer {
                env::var(key).ok().filter(|s| !s.trim().is_empty())
            } else {
                None
            }
        };
        if let Some(bot) = self.bot_id.or_else(|| inferred("PONTIA_BOT_ID")) {
            data["delivery_target_kind"] = json!("bot");
            data["delivery_target_id"] = json!(bot);
            data["delivery_topic_id"] =
                json!(self.topic_id.or_else(|| inferred("PONTIA_BOT_TOPIC_ID")));
        } else {
            if self.topic_id.is_some() {
                return Err("--topic-id requires a Bot".into());
            }
            let session = self
                .session_id
                .or_else(|| inferred("PONTIA_SESSION_ID"))
                .ok_or("Specify --bot-id or --session-id")?;
            data["delivery_target_kind"] = json!("session");
            data["delivery_target_id"] = json!(session);
        }
        Ok(())
    }
}

pub(crate) async fn run(cmd: TriggerCommand) -> Result<(), String> {
    let config = AppConfig::from_env().map_err(|e| e.to_string())?;
    let (addr, token) = local_credentials(&config)?;
    let base = Url::parse(&format!("http://{addr}/local/triggers")).map_err(|e| e.to_string())?;
    let client = Client::new();
    let request = |method: Method, segments: &[&str]| {
        let mut url = base.clone();
        url.path_segments_mut().expect("HTTP URL").extend(segments);
        client.request(method, url).bearer_auth(&token)
    };
    let req = match cmd.command {
        Action::Create {
            name,
            source,
            fields,
            notify_on_recovery,
            disabled,
        } => {
            let mut data =
                json!({"name":name,"source_kind":source.replace('-',"_"),"disabled":disabled});
            fields.apply(&mut data, true, Some(notify_on_recovery))?;
            request(Method::POST, &[]).json(&data)
        }
        Action::List { topic_id, source } => request(Method::GET, &[]).query(&[
            ("topic_id", topic_id),
            ("source_kind", source.map(|s| s.replace('-', "_"))),
        ]),
        Action::Show { id } => request(Method::GET, &[&id]),
        Action::Update {
            id,
            name,
            fields,
            notify_on_recovery,
            enable,
        } => {
            let mut data = json!({});
            if let Some(name) = name {
                data["name"] = json!(name)
            }
            if enable {
                data["enable"] = json!(true)
            }
            fields.apply(&mut data, false, notify_on_recovery)?;
            if data == json!({}) {
                return Err("Specify a change to the trigger".into());
            }
            if let Some(Value::Object(changes)) = data.get_mut("source_config") {
                let mut current = send(request(Method::GET, &[&id])).await?;
                let config = current["source_config"]
                    .as_object_mut()
                    .ok_or("Missing source configuration")?;
                config.append(changes);
                data["source_config"] = current["source_config"].take();
            }
            request(Method::PATCH, &[&id]).json(&data)
        }
        Action::Enable { id } => request(Method::POST, &[&id, "enable"]),
        Action::Disable { id } => request(Method::POST, &[&id, "disable"]),
        Action::Events { id, limit } => {
            request(Method::GET, &[&id, "events"]).query(&[("limit", limit)])
        }
        Action::Test { id, send } => {
            request(Method::POST, &[&id, "test"]).json(&json!({"dry_run":!send}))
        }
        Action::Delete { id } => {
            send_optional(request(Method::DELETE, &[&id])).await?;
            return print_data(&json!(id), cmd.json);
        }
    };
    print_data(&send(req).await?, cmd.json)
}
