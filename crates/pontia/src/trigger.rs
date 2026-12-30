mod github;
use crate::command_output::{local_credentials, print_data, send, send_optional};
use clap::{Args, Subcommand, ValueEnum};
use github::{GithubCommand, GithubFields};
use pontia_config::AppConfig;
use pontia_trigger::ActionConfig;
use reqwest::{Client, Method, Url};
use serde_json::{Value, json};
use std::{env, num::NonZeroU32, path::PathBuf};

const TRIGGER_HELP: &str =
    "Start with 'pontia trigger catalog' to see sources and 'pontia trigger list' for trigger IDs.
Create returns a trigger ID. Use 'pontia trigger create --help' for source requirements.
A Bot can manage its own triggers and topics. A topic or standalone Session
can only manage its own triggers.

Examples:
  pontia trigger create --name CPU --cpu 90
  pontia trigger github apps
  pontia trigger secret list
  pontia trigger show <id>
  pontia trigger test <id>
  pontia trigger test <id> --send
  pontia trigger events <id> --limit 5

Renew a webhook URL and update the sender immediately:
  pontia trigger webhook rotate <id>
  pontia trigger show <id>";

const CREATE_HELP: &str = "Delivery defaults to the current Bot and topic or Session. Outside a Session,
add --bot-id <bot> or --session-id <session> to each create command.

System load requires at least one threshold (percentage above 0 and at most 100):
  pontia trigger create --name Load --source system-load --cpu 90 --memory 85 --sustain 60

Watch an absolute file path or direct directory entries:
  pontia trigger create --name Reports --source path-watch --path /srv/reports --extension csv

Follow a public RSS, Atom or JSON feed. The first poll is silent.
  pontia trigger create --name Releases --source rss --url https://example.org/feed --keyword release

GitHub requires at least one subscribed event. Connect an App in Dashboard at
/triggers/new if needed. With one App, omit --app-id. With several, pass its app_record_id.
  pontia trigger github apps
  pontia trigger create --name CI --source github --event workflow_run --repo owner/repo --branch main --conclusion failure

X requires a Filtered Stream rule and a bearer token stored as a secret:
  pontia trigger create --name Posts --source x-stream --rule 'from:example' --secret x-token

Use secret names from 'pontia trigger secret list' for incoming webhooks:
  pontia trigger create --name Issues --source linear --secret linear-key
  pontia trigger create --name Errors --source sentry --secret sentry-key
  pontia trigger create --name Store --source shopify --secret shopify-key
  pontia trigger create --name Orders --source paddle --secret paddle-key
  pontia trigger create --name Deploy --source webhook --secret deploy-key
  pontia trigger create --name Build --source webhook --auth-mode basic-auth --basic-username ci --secret build-password
  pontia trigger create --name Release --source webhook --auth-mode header-token --token-header Authorization --token-prefix 'Bearer ' --secret release-key

Linear, Paddle, Sentry, Shopify and generic webhook triggers start disabled if you omit the
secret. For Stripe, pass --disabled to omit the secret.
Register the URL from show with the provider, then
import the signing secret and enable the trigger:
  pontia trigger create --name Payments --source stripe --disabled
  pontia trigger show <id>
  pontia trigger update <id> --secret-file <path>
  pontia trigger enable <id>";

const UPDATE_HELP: &str = "Use 'pontia trigger show <id>' to check the source and current settings.
Omitted options keep their settings. Each supplied GitHub list replaces that list.
To move delivery, specify the new target. A Bot can target its own topics.
Moving between Bots or Sessions requires a local administrator.

Examples:
  pontia trigger update <id> --cpu 95 --notify-on-recovery false
  pontia trigger update <id> --event push --event pull_request --branch main
  pontia trigger update <id> --rule 'from:example -is:retweet' --secret x-token
  pontia trigger update <id> --bot-id <bot> --topic-id <topic>

After registering the webhook URL, import the signing secret and enable the trigger:
  pontia trigger update <id> --secret-file <path> --enable";

const TEST_HELP: &str =
    "Preview by default. Add --send to deliver a real test to the configured target.
  pontia trigger test <id>
  pontia trigger test <id> --send

For Sentry, pass the resource as --event (sentry-hook-resource) and include action in the JSON body:
  pontia trigger test <id> --event issue --payload-file issue.json

For a Shopify topic and JSON payload:
  pontia trigger test <id> --event orders/create --payload-file order.json

For a custom GitHub sample, supply both event and JSON body:
  pontia trigger test <id> --event workflow_run --payload-file run.json

For Linear and Stripe, include type in the JSON event. For Paddle, include
event_type. Omit --event for all three:
  pontia trigger test <id> --payload-file stripe.json";

const SECRET_HELP: &str =
    "List names only. Use --secret with a stored name. Never pass a secret value.
  pontia trigger secret list
  pontia trigger create --name Deploy --source webhook --secret deploy-key
  pontia trigger create --name Build --source webhook --auth-mode basic-auth --basic-username ci --secret build-password
  pontia trigger create --name Release --source webhook --auth-mode header-token --token-header Authorization --token-prefix 'Bearer ' --secret release-key

You can import a UTF-8 file during create or update.
Pair --secret-file with --secret to choose a new name, or omit --secret for an automatic name.
  pontia trigger update <id> --secret deploy-key-v2 --secret-file <path>";

#[derive(Debug, Args)]
#[command(after_help = TRIGGER_HELP)]
pub(crate) struct TriggerCommand {
    #[command(subcommand)]
    command: Action,
    /// Print results as JSON
    #[arg(long, global = true)]
    json: bool,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
enum Source {
    SystemLoad,
    PathWatch,
    Rss,
    Webhook,
    Linear,
    Paddle,
    Sentry,
    Shopify,
    Stripe,
    Github,
    XStream,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// List built-in trigger apps and visible trigger counts
    Catalog,
    /// Create a trigger and print its ID
    #[command(after_help = CREATE_HELP)]
    Create {
        /// Trigger name (1-120 characters)
        #[arg(long)]
        name: String,
        /// Choose the source and use its options below
        #[arg(long, value_enum, default_value = "system-load")]
        source: Source,
        #[command(flatten, next_help_heading = "Generic webhook (--source webhook)")]
        webhook: WebhookFields,
        #[command(
            flatten,
            next_help_heading = "Secrets (webhook, linear, paddle, sentry, shopify, stripe, x-stream)"
        )]
        secrets: SecretFields,
        #[command(flatten, next_help_heading = "GitHub")]
        github: GithubFields,
        /// Stream expression (required on creation)
        #[arg(long, help_heading = "X Filtered Stream (x-stream)")]
        rule: Option<String>,
        #[command(flatten, next_help_heading = None)]
        fields: Fields,
        /// Notify when load returns to normal
        #[arg(long, help_heading = "System load")]
        notify_on_recovery: bool,
        /// Create paused. Required for Stripe when omitting the signing secret
        #[arg(long)]
        disabled: bool,
    },
    /// List visible triggers
    List {
        /// Only list triggers targeting this Bot topic
        #[arg(long)]
        topic_id: Option<String>,
        /// Only list triggers of this source
        #[arg(long, value_enum)]
        source: Option<Source>,
    },
    /// Show configuration, latest event and webhook URL when applicable
    Show {
        /// Trigger ID from pontia trigger list
        id: String,
    },
    /// Edit a rule or transfer its notifications
    #[command(after_help = UPDATE_HELP)]
    Update {
        /// Trigger ID from pontia trigger list
        id: String,
        /// New trigger name (1-120 characters)
        #[arg(long)]
        name: Option<String>,
        #[command(
            flatten,
            next_help_heading = "Secrets (webhook, linear, paddle, sentry, shopify, stripe, x-stream)"
        )]
        secrets: SecretFields,
        #[command(flatten, next_help_heading = "GitHub")]
        github: GithubFields,
        /// Stream expression (required on creation)
        #[arg(long, help_heading = "X Filtered Stream (x-stream)")]
        rule: Option<String>,
        #[command(flatten, next_help_heading = None)]
        fields: Fields,
        /// Turn recovery notifications on or off
        #[arg(long, help_heading = "System load", action = clap::ArgAction::Set)]
        notify_on_recovery: Option<bool>,
        /// Enable the trigger as part of this update
        #[arg(long)]
        enable: bool,
    },
    /// Start or resume trigger notifications
    Enable {
        /// Trigger ID from pontia trigger list
        id: String,
    },
    /// Pause notifications while retaining the rule and history
    Disable {
        /// Trigger ID from pontia trigger list
        id: String,
    },
    /// Manage connected GitHub Apps
    Github {
        #[command(subcommand)]
        command: GithubCommand,
    },
    /// Find reusable secret names for create and update
    #[command(after_help = SECRET_HELP)]
    Secret {
        #[command(subcommand)]
        command: SecretCommand,
    },
    /// Renew webhook URLs for webhook, Linear, Paddle, Sentry, Shopify or Stripe
    Webhook {
        #[command(subcommand)]
        command: WebhookCommand,
    },
    /// Preview a notification or send a real test with --send
    #[command(after_help = TEST_HELP)]
    Test {
        /// Trigger ID from pontia trigger list
        id: String,
        /// GitHub event, Sentry resource, Shopify topic or generic webhook event header value
        #[arg(long)]
        event: Option<String>,
        /// JSON body for GitHub, webhook, Linear, Paddle, Sentry, Shopify or Stripe
        #[arg(long)]
        payload_file: Option<std::path::PathBuf>,
        /// Deliver a real test notification
        #[arg(long)]
        send: bool,
    },
    /// Show recent events, newest first
    Events {
        /// Trigger ID from pontia trigger list
        id: String,
        /// Maximum number of events to return (positive integer)
        #[arg(long, default_value = "20")]
        limit: NonZeroU32,
    },
    /// Delete the trigger and its event history
    Delete {
        /// Trigger ID from pontia trigger list
        id: String,
    },
}

#[derive(Debug, Subcommand)]
enum SecretCommand {
    /// List secret names for --secret without revealing values
    List,
}

#[derive(Debug, Subcommand)]
enum WebhookCommand {
    /// Immediately revoke the old URL and issue a new one
    #[command(
        after_help = "Renew the URL for webhook, Linear, Paddle, Sentry, Shopify or Stripe:
  pontia trigger webhook rotate <id>
  pontia trigger show <id>
Update the sender with the new URL. For GitHub use 'pontia trigger github rotate <app_id>'."
    )]
    Rotate {
        /// Trigger ID from pontia trigger list
        id: String,
    },
}

#[derive(Debug, Args)]
struct SecretFields {
    /// Existing secret name, or a new name for --secret-file
    #[arg(long)]
    secret: Option<String>,
    /// Import a UTF-8 file under a new or automatic name
    #[arg(long, value_name = "PATH")]
    secret_file: Option<PathBuf>,
}

impl SecretFields {
    fn specified(&self) -> bool {
        self.secret.is_some() || self.secret_file.is_some()
    }

    fn validate_source(&self, source: Source) -> Result<(), String> {
        if self.specified()
            && matches!(
                source,
                Source::SystemLoad | Source::PathWatch | Source::Rss | Source::Github
            )
        {
            return Err(
                "--secret or --secret-file requires a webhook, Linear, Paddle, Sentry, Shopify, Stripe or X trigger"
                    .into(),
            );
        }
        Ok(())
    }

    async fn resolve(
        self,
        source: Source,
        request: impl FnOnce() -> reqwest::RequestBuilder,
    ) -> Result<Option<String>, String> {
        let Some(path) = self.secret_file else {
            return Ok(self.secret);
        };
        let contents = std::fs::read_to_string(&path)
            .map_err(|e| format!("Cannot read secret file {}: {e}", path.display()))?;
        let value = contents.trim_end_matches(['\r', '\n']);
        if value.trim().is_empty() {
            return Err("Secret file is empty".into());
        }
        let name = match self.secret {
            Some(name) => name,
            None => {
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                let stem = filename
                    .strip_suffix(".secret.txt")
                    .or_else(|| filename.strip_suffix("secret.txt"))
                    .unwrap_or(&filename);
                let mut prefix = stem
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("-")
                    .to_ascii_lowercase();
                if prefix.is_empty() {
                    prefix = source.to_possible_value().unwrap().get_name().to_owned();
                }
                let suffix = getrandom::u32().map_err(|e| e.to_string())? as u16;
                format!("{prefix}-{suffix:04x}")
            }
        };
        send(request().json(&json!({"name":name,"value":value}))).await?;
        Ok(Some(name))
    }
}

#[derive(Debug, Args, Default, PartialEq)]
struct WebhookFields {
    /// Webhook preset (default generic)
    #[arg(long, value_parser=["generic"])]
    preset: Option<String>,
    /// Authentication method (default hmac-sha256)
    #[arg(long, value_parser=["hmac-sha256","standard-webhooks","header-token","basic-auth"])]
    auth_mode: Option<String>,
    /// Username for basic-auth. Use --secret for the password secret name
    #[arg(long)]
    basic_username: Option<String>,
    /// Header carrying the shared token (header-token only, default X-Webhook-Token)
    #[arg(long)]
    token_header: Option<String>,
    /// Exact prefix before the token, including spaces (header-token only, default empty)
    #[arg(long)]
    token_prefix: Option<String>,
    /// Generate a named secret on this device (local administrator only)
    #[arg(long, conflicts_with_all = ["secret", "secret_file"])]
    generate_secret: Option<String>,
}

impl WebhookFields {
    fn config(&self, secret: Option<String>) -> Value {
        let preset = self.preset.as_deref().unwrap_or("generic");
        let mode = self.auth_mode.as_deref().unwrap_or("hmac-sha256");
        let name = secret
            .as_deref()
            .or(self.generate_secret.as_deref())
            .unwrap_or_default();
        let mut auth = json!({"mode":mode.replace('-',"_"),"secret_name":name});
        if let Some(username) = &self.basic_username {
            auth["username"] = json!(username);
        }
        if let Some(header) = &self.token_header {
            auth["header"] = json!(header);
        }
        if let Some(prefix) = &self.token_prefix {
            auth["prefix"] = json!(prefix);
        }
        json!({"preset":preset,"auth":auth})
    }
}

#[derive(Debug, Args)]
struct Fields {
    /// Public RSS, Atom or JSON Feed URL
    #[arg(help_heading = "RSS", long)]
    url: Option<String>,
    /// Match title or summary (empty to clear)
    #[arg(help_heading = "RSS", long)]
    keyword: Option<String>,
    /// Absolute file or directory path
    #[arg(help_heading = "Path watch", long)]
    path: Option<String>,
    /// Exact directory entry name (empty to clear)
    #[arg(help_heading = "Path watch", long)]
    filename: Option<String>,
    /// Directory entry extension, e.g. csv (empty to clear)
    #[arg(help_heading = "Path watch", long)]
    extension: Option<String>,
    /// CPU usage threshold (%)
    #[arg(help_heading = "System load", long, value_parser = percent)]
    cpu: Option<f64>,
    /// Memory usage threshold (%)
    #[arg(help_heading = "System load", long, value_parser = percent)]
    memory: Option<f64>,
    /// Disk usage threshold (%)
    #[arg(help_heading = "System load", long, value_parser = percent)]
    disk: Option<f64>,
    /// Absolute path on the filesystem to monitor (default /)
    #[arg(help_heading = "System load", long)]
    disk_path: Option<String>,
    /// Combine system load thresholds (default any) or GitHub --rules (default all)
    #[arg(long = "match", value_parser = ["any", "all"])]
    match_mode: Option<String>,
    /// Seconds thresholds must remain met (0-3600, default 60)
    #[arg(help_heading = "System load", long)]
    sustain: Option<u32>,
    /// Seconds between checks (RSS 300-86400, default 900. Load or path 5-3600, default 15)
    #[arg(long)]
    interval: Option<u32>,
    /// Seconds to suppress repeat alerts (0-86400, default 300 for load, 0 otherwise)
    #[arg(long)]
    cooldown: Option<u32>,
    /// Text to include with notifications (up to 1000 characters)
    #[arg(long)]
    note: Option<String>,
    /// Deliver to this Bot, optionally with --topic-id
    #[arg(long, conflicts_with = "session_id")]
    bot_id: Option<String>,
    /// Target a topic of the specified or current Bot
    #[arg(long, conflicts_with = "session_id")]
    topic_id: Option<String>,
    /// Deliver to a Session instead of a Bot or topic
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
            "path": self.path,
            "url": self.url,
            "keyword": self.keyword,
            "filename": self.filename,
            "extension": self.extension,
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

fn secret_names(data: Value) -> Result<Vec<String>, String> {
    serde_json::from_value(data).map_err(|_| "Invalid trigger secret names".into())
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
    let create_secret = || {
        client
            .post(format!("http://{addr}/api/v1/trigger-secrets"))
            .bearer_auth(&token)
    };
    let req = match cmd.command {
        Action::Create {
            name,
            source,
            webhook,
            secrets,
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
            if webhook.basic_username.is_some()
                != (webhook.auth_mode.as_deref() == Some("basic-auth"))
            {
                return Err("Use --basic-username and --auth-mode basic-auth together".into());
            }
            if (webhook.token_header.is_some() || webhook.token_prefix.is_some())
                && webhook.auth_mode.as_deref() != Some("header-token")
            {
                return Err(
                    "--token-header and --token-prefix require --auth-mode header-token".into(),
                );
            }
            secrets.validate_source(source)?;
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
                    let rule = rule.ok_or("Specify --rule")?;
                    let secret = secrets
                        .resolve(source, create_secret)
                        .await?
                        .ok_or("Specify --secret or --secret-file")?;
                    data["source_config"] = json!({"secret_name":secret,"rule":rule});
                }
                Source::Linear | Source::Paddle | Source::Sentry | Source::Shopify => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err(format!(
                            "Load options cannot be used with {source:?} triggers"
                        ));
                    }
                    let secret = secrets.resolve(source, create_secret).await?;
                    data["source_config"] = json!({"secret_name":secret.unwrap_or_default()});
                }
                Source::Stripe => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with Stripe triggers".into());
                    }
                    let secret = secrets.resolve(source, create_secret).await?;
                    let name = secret.or_else(|| disabled.then(String::new)).ok_or(
                        "Specify --secret, --secret-file or use --disabled to get the Stripe endpoint URL",
                    )?;
                    data["source_config"] = json!({"secret_name":name});
                }
                Source::Webhook => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?;
                    if data["source_config"] != json!({}) || data.get("poll_interval_sec").is_some()
                    {
                        return Err("Load options cannot be used with webhook triggers".into());
                    }
                    let secret = secrets.resolve(source, create_secret).await?;
                    data["source_config"] = webhook.config(secret);
                    if let Some(name) = webhook.generate_secret {
                        if env::var_os("PONTIA_SESSION_TOKEN").is_some() {
                            return Err("--generate-secret requires a local administrator".into());
                        }
                        let created =
                            send(create_secret().json(&json!({"name":name,"generate":true})))
                                .await?;
                        data["source_config"]["auth"]["secret_name"] = json!(
                            created["name"]
                                .as_str()
                                .ok_or("Missing trigger secret name")?
                        );
                    }
                }
                Source::PathWatch | Source::Rss => {
                    fields.apply(&mut data, true, notify_on_recovery.then_some(true))?
                }
                Source::SystemLoad => fields.apply(&mut data, true, Some(notify_on_recovery))?,
            }
            request(Method::POST, &[]).json(&data)
        }
        Action::Secret {
            command: SecretCommand::List,
        } => {
            let names = secret_names(send(request(Method::GET, &["secrets"])).await?)?;
            if cmd.json {
                return print_data(&json!(names), true);
            }
            for name in names {
                println!("{name}");
            }
            return Ok(());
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
            secrets,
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
            let config_options = data.get("source_config").is_some();
            if rule.is_some()
                || secrets.specified()
                || github_options
                || mode.is_some()
                || config_options
            {
                let mut current = send(request(Method::GET, &[&id])).await?;
                let source: Source = serde_json::from_value(current["source_kind"].take())
                    .map_err(|e| e.to_string())?;
                secrets.validate_source(source)?;
                if rule.is_some() && source != Source::XStream {
                    return Err("--rule requires an X trigger".into());
                }
                if github_options && source != Source::Github {
                    return Err("GitHub options require a GitHub trigger".into());
                }
                if (config_options || data.get("poll_interval_sec").is_some())
                    && !matches!(source, Source::SystemLoad | Source::PathWatch | Source::Rss)
                {
                    return Err("Polling options require a matching polling trigger".into());
                }
                if mode.is_some() && !matches!(source, Source::SystemLoad | Source::Github) {
                    return Err("--match requires a system load or GitHub trigger".into());
                }
                let secret = secrets.resolve(source, create_secret).await?;
                let config = &mut current["source_config"];
                match source {
                    Source::Github => github.apply(config, mode),
                    Source::Linear
                    | Source::Paddle
                    | Source::Sentry
                    | Source::Shopify
                    | Source::Stripe
                    | Source::XStream => {
                        if let Some(rule) = rule {
                            config["rule"] = json!(rule)
                        }
                        if let Some(secret) = secret {
                            config["secret_name"] = json!(secret)
                        }
                    }
                    Source::SystemLoad | Source::PathWatch | Source::Rss => {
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
                        config["auth"]["secret_name"] = json!(secret);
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
                } else if row["source_kind"] != "webhook"
                    && row["source_kind"] != "github"
                    && row["source_kind"] != "sentry"
                    && row["source_kind"] != "shopify"
                {
                    return Err(
                        "Samples require a webhook, Linear, Paddle, Sentry, Shopify, Stripe or GitHub trigger"
                            .into(),
                    );
                }
                let mut sample = json!({});
                if let Some(event) = event {
                    let header = if row["source_kind"] == "github" {
                        "x-github-event"
                    } else if row["source_kind"] == "sentry" {
                        "sentry-hook-resource"
                    } else if row["source_kind"] == "shopify" {
                        "x-shopify-topic"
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

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};

    #[test]
    fn trigger_help_documents_every_command_and_argument() {
        fn check(command: &clap::Command) {
            assert!(command.get_about().is_some(), "{}", command.get_name());
            for arg in command.get_arguments() {
                assert!(
                    arg.get_help().is_some(),
                    "{} {}",
                    command.get_name(),
                    arg.get_id()
                );
            }
            for child in command.get_subcommands() {
                check(child);
            }
        }

        let cli = crate::Cli::command();
        let trigger = cli.find_subcommand("trigger").unwrap();
        check(trigger);
    }

    #[test]
    fn trigger_help_shows_setup_and_delivery_examples() {
        for (path, example) in [
            ("trigger", "webhook rotate <id>"),
            ("trigger create", "--source stripe --disabled"),
            ("trigger update", "--secret-file <path>"),
            ("trigger test", "test <id> --send"),
            ("trigger secret", "secret list"),
        ] {
            let args = ["pontia"]
                .into_iter()
                .chain(path.split_whitespace())
                .chain(["--help"]);
            let help = crate::Cli::try_parse_from(args).unwrap_err();
            assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
            assert!(help.to_string().contains(example), "{path}");
        }
    }

    #[test]
    fn secret_listing_rejects_value_bearing_responses_without_echoing_them() {
        let data = serde_json::json!([{"name":"deploy","value":"private-token"}]);
        assert_eq!(
            super::secret_names(data).unwrap_err(),
            "Invalid trigger secret names"
        );
    }

    #[test]
    fn generating_a_webhook_secret_conflicts_with_import_and_reference() {
        for flag in ["--secret-file", "--secret"] {
            let error = crate::Cli::try_parse_from([
                "pontia",
                "trigger",
                "create",
                "--name",
                "Deploy",
                "--source",
                "webhook",
                "--generate-secret",
                "generated",
                flag,
                "provided",
            ])
            .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
    }
}
