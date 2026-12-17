mod github;
use crate::command_output::{local_credentials, print_data, send, send_optional};
use clap::{Args, Subcommand};
use github::{GithubCommand, GithubFields};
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

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
enum Source {
    SystemLoad,
    Webhook,
    Linear,
    Paddle,
    Stripe,
    Github,
    XStream,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// List built-in trigger apps and visible trigger counts
    Catalog,
    /// Create a system load, GitHub, Linear, Paddle, Stripe, X or webhook trigger
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, value_enum, default_value = "system-load")]
        source: Source,
        #[command(flatten)]
        webhook: WebhookFields,
        /// Name of an existing trigger secret
        #[arg(long, conflicts_with = "generate_secret")]
        secret: Option<String>,

        #[command(flatten)]
        github: GithubFields,
        /// X Filtered Stream expression
        #[arg(long)]
        rule: Option<String>,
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
        #[arg(long, value_enum)]
        source: Option<Source>,
    },
    /// Show the rule and latest sample
    Show {
        id: String,
    },
    /// Edit a rule or transfer its notifications
    Update {
        /// Name of an existing Linear, Paddle or Stripe signing secret or X bearer token
        #[arg(long)]
        secret: Option<String>,
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        github: GithubFields,
        /// X Filtered Stream expression
        #[arg(long)]
        rule: Option<String>,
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
    /// Manage connected GitHub Apps
    Github {
        #[command(subcommand)]
        command: GithubCommand,
    },
    /// Manage webhook URLs
    Webhook {
        #[command(subcommand)]
        command: WebhookCommand,
    },
    /// Preview a notification without sending it
    Test {
        id: String,
        #[arg(long)]
        event: Option<String>,
        #[arg(long)]
        payload_file: Option<std::path::PathBuf>,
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

#[derive(Debug, Subcommand)]
enum WebhookCommand {
    /// Immediately revoke the old URL and issue a new one
    Rotate { id: String },
}

#[derive(Debug, Args, Default, PartialEq)]
struct WebhookFields {
    #[arg(long, value_parser=["generic"])]
    preset: Option<String>,
    #[arg(long, value_parser=["hmac-sha256","standard-webhooks"])]
    auth_mode: Option<String>,
    /// Generate a named secret on this device (local administrator only)
    #[arg(long)]
    generate_secret: Option<String>,
}

impl WebhookFields {
    fn config(&self, secret: Option<String>) -> Result<Value, String> {
        let preset = self.preset.as_deref().unwrap_or("generic");
        let mode = self.auth_mode.as_deref().unwrap_or("hmac-sha256");
        let name = secret
            .as_ref()
            .or(self.generate_secret.as_ref())
            .ok_or("Specify --secret or --generate-secret")?;
        Ok(json!({"preset":preset,"auth":{"mode":mode.replace('-',"_"),"secret_name":name}}))
    }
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
            webhook,
            secret,
            mut github,
            rule,
            mut fields,
            notify_on_recovery,
            disabled,
        } => {
            let mut data = json!({"name":name,"source_kind":source,"disabled":disabled});
            if source != Source::Github && github != GithubFields::default() {
                return Err("GitHub options require --source github".into());
            }
            if source != Source::XStream && rule.is_some() {
                return Err("--rule requires --source x-stream".into());
            }
            if source != Source::Webhook && webhook != WebhookFields::default() {
                return Err("Webhook options require --source webhook".into());
            }
            if secret.is_some()
                && !matches!(
                    source,
                    Source::Webhook
                        | Source::Linear
                        | Source::Paddle
                        | Source::Stripe
                        | Source::XStream
                )
            {
                return Err(
                    "--secret requires --source webhook, linear, paddle, stripe or x-stream".into(),
                );
            }
            match source {
                Source::Github => {
                    let mode = fields.match_mode.take();
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with GitHub triggers".into());
                    }
                    if github.event.is_empty() {
                        return Err("Specify at least one --event".into());
                    }
                    if github.app_id.is_none() {
                        github.select(&send(request(Method::GET, &["github", "apps"])).await?)?;
                    }
                    github.apply(&mut data["source_config"], mode);
                }
                Source::XStream => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with X triggers".into());
                    }
                    let secret = secret.ok_or("Specify --secret")?;
                    let rule = rule.ok_or("Specify --rule")?;
                    data["source_config"] = json!({"secret_name":secret,"rule":rule});
                }
                Source::Linear | Source::Paddle => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err(format!(
                            "Load options cannot be used with {source:?} triggers"
                        ));
                    }
                    data["source_config"] =
                        json!({"secret_name":secret.ok_or("Specify --secret")?});
                }
                Source::Stripe => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with Stripe triggers".into());
                    }
                    let name = secret.or_else(|| disabled.then(String::new)).ok_or(
                        "Specify --secret or use --disabled to get the Stripe endpoint URL",
                    )?;
                    data["source_config"] = json!({"secret_name":name});
                }
                Source::Webhook => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with webhook triggers".into());
                    }
                    data["source_config"] = webhook.config(secret)?;
                    if let Some(name) = webhook.generate_secret {
                        if env::var_os("PONTIA_SESSION_TOKEN").is_some() {
                            return Err("--generate-secret requires a local administrator".into());
                        }
                        let created = send(
                            client
                                .post(format!("http://{addr}/api/v1/trigger-secrets"))
                                .bearer_auth(&token)
                                .json(&json!({"name":name,"generate":true})),
                        )
                        .await?;
                        data["source_config"]["auth"]["secret_name"] = json!(
                            created["name"]
                                .as_str()
                                .ok_or("Missing trigger secret name")?
                        );
                    }
                }
                Source::SystemLoad => fields.apply(&mut data, true, Some(notify_on_recovery))?,
            }
            request(Method::POST, &[]).json(&data)
        }
        Action::Catalog => {
            let data = send(request(Method::GET, &["catalog"])).await?;
            if cmd.json {
                return print_data(&data, true);
            }
            let rows: Vec<(String, String)> =
                serde_json::from_value(data).map_err(|e| e.to_string())?;
            for (id, status) in rows {
                println!("trigger:{id} {status}");
            }
            return Ok(());
        }
        Action::List { topic_id, source } => request(Method::GET, &[])
            .query(&[("topic_id", topic_id)])
            .query(&[("source_kind", source)]),
        Action::Show { id } => {
            let row = send(request(Method::GET, &[&id])).await?;
            print_data(&row, cmd.json)?;
            if !cmd.json
                && let Some(url) = row["webhook"]["hook_url"].as_str()
            {
                println!("This unsigned probe should fail webhook authentication.");
                println!("curl -i --json '{{}}' '{}'", url.replace('\'', "'\\''"));
            }
            return Ok(());
        }
        Action::Github { command } => {
            if !matches!(command, GithubCommand::Apps)
                && env::var_os("PONTIA_SESSION_TOKEN").is_some()
            {
                return Err("Managing GitHub Apps requires a local administrator".into());
            }
            let admin = |method, segments: &[&str]| {
                let mut url = base.clone();
                url.set_path("/api/v1/triggers/github/apps");
                url.path_segments_mut().expect("HTTP URL").extend(segments);
                client.request(method, url).bearer_auth(&token)
            };
            match command {
                GithubCommand::Apps => {
                    let apps = send(request(Method::GET, &["github", "apps"])).await?;
                    if !cmd.json && apps == json!([]) {
                        println!("{}", github::CONNECT);
                        return Ok(());
                    }
                    return print_data(&apps, cmd.json);
                }
                GithubCommand::Refresh { app_id } => admin(Method::POST, &[&app_id, "refresh"]),
                GithubCommand::Rotate { app_id } => admin(Method::POST, &[&app_id, "rotate"]),
                GithubCommand::Unlink { app_id, force } => {
                    send_optional(admin(Method::DELETE, &[&app_id]).query(&[("force", force)]))
                        .await?;
                    return print_data(&json!(app_id), cmd.json);
                }
            }
        }
        Action::Webhook { command } => match command {
            WebhookCommand::Rotate { id } => request(Method::POST, &[&id, "webhook", "rotate"]),
        },
        Action::Update {
            id,
            name,
            github,
            rule,
            secret,
            mut fields,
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
            let mode = fields.match_mode.take();
            fields.apply(&mut data, false, notify_on_recovery)?;

            let github_options = github != GithubFields::default();
            let load_options = data.get("source_config").is_some();
            if rule.is_some()
                || secret.is_some()
                || github_options
                || mode.is_some()
                || load_options
            {
                let mut current = send(request(Method::GET, &[&id])).await?;
                let source: Source = serde_json::from_value(current["source_kind"].take())
                    .map_err(|e| e.to_string())?;
                if secret.is_some()
                    && !matches!(
                        source,
                        Source::Linear | Source::Paddle | Source::Stripe | Source::XStream
                    )
                {
                    return Err("--secret requires a Linear, Paddle, Stripe or X trigger".into());
                }
                if rule.is_some() && source != Source::XStream {
                    return Err("--rule requires an X trigger".into());
                }
                if github_options && source != Source::Github {
                    return Err("GitHub options require a GitHub trigger".into());
                }
                if (load_options || data.get("poll_interval_sec").is_some())
                    && source != Source::SystemLoad
                {
                    return Err("Load options require a system load trigger".into());
                }
                if mode.is_some() && !matches!(source, Source::SystemLoad | Source::Github) {
                    return Err("--match requires a system load or GitHub trigger".into());
                }
                let config = &mut current["source_config"];
                match source {
                    Source::Github => github.apply(config, mode),
                    Source::Linear | Source::Paddle | Source::Stripe | Source::XStream => {
                        if let Some(rule) = rule {
                            config["rule"] = json!(rule)
                        }
                        if let Some(secret) = secret {
                            config["secret_name"] = json!(secret)
                        }
                    }
                    Source::SystemLoad => {
                        if let Some(mode) = mode {
                            config["match_mode"] = json!(mode)
                        }
                        if let Some(Value::Object(changes)) = data.get_mut("source_config") {
                            config
                                .as_object_mut()
                                .ok_or("Missing source configuration")?
                                .append(changes);
                        }
                    }
                    Source::Webhook => {
                        return Err("Cannot edit webhook configuration with these options".into());
                    }
                }
                data["source_config"] = current["source_config"].take();
            }
            if data == json!({}) {
                return Err("Specify a change to the trigger".into());
            }
            request(Method::PATCH, &[&id]).json(&data)
        }
        Action::Enable { id } => request(Method::POST, &[&id, "enable"]),
        Action::Disable { id } => request(Method::POST, &[&id, "disable"]),
        Action::Events { id, limit } => {
            request(Method::GET, &[&id, "events"]).query(&[("limit", limit)])
        }
        Action::Test {
            id,
            send: deliver,
            event,
            payload_file,
        } => {
            let mut data = json!({"dry_run":!deliver});
            if event.is_some() || payload_file.is_some() {
                let row = send(request(Method::GET, &[&id])).await?;
                if row["source_kind"] == "linear" {
                    if event.is_some() {
                        return Err("Provide type in the Linear payload file".into());
                    }
                } else if row["source_kind"] == "paddle" {
                    if event.is_some() {
                        return Err("Provide event_type in the Paddle payload file".into());
                    }
                } else if row["source_kind"] == "stripe" {
                    if event.is_some() {
                        return Err("Supply the Stripe event with --payload-file".into());
                    }
                } else if row["source_kind"] != "webhook" && row["source_kind"] != "github" {
                    return Err(
                        "Samples require a webhook, Linear, Paddle, Stripe or GitHub trigger"
                            .into(),
                    );
                }
                let mut sample = json!({});
                if let Some(event) = event {
                    let header = if row["source_kind"] == "github" {
                        "x-github-event"
                    } else {
                        "x-webhook-event"
                    };
                    sample["headers"] = json!({(header):event});
                }
                if let Some(path) = payload_file {
                    let payload =
                        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    sample["body"] = serde_json::from_slice(&payload)
                        .map_err(|e| format!("Invalid JSON payload: {e}"))?;
                }
                data["sample"] = sample;
            }
            request(Method::POST, &[&id, "test"]).json(&data)
        }
        Action::Delete { id } => {
            send_optional(request(Method::DELETE, &[&id])).await?;
            return print_data(&json!(id), cmd.json);
        }
    };
    print_data(&send(req).await?, cmd.json)
}
