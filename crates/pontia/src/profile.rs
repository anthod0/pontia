mod templates;

use clap::{ArgGroup, Args, Subcommand};
use pontia_bot::conversation::profiles::ProfileClient;
use serde::Serialize;
use std::{env, time::Duration};

pub(super) const CREATE_HELP: &str = "Run `pontia profile templates` before creating a Profile. Check available clients and models with `pontia profile clients` and `pontia profile models --client TYPE/KEY`. Customize the template for the user’s requirements and keep unspecified fields at their template defaults.";

#[derive(Debug, Args)]
#[command(after_help = CREATE_HELP)]
pub(crate) struct ProfileArgs {
    /// Print the result as JSON instead of plain text
    #[arg(long, global = true)]
    pub(crate) json: bool,
    #[command(subcommand)]
    pub(crate) command: ProfileCommand,
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum ProfileCommand {
    /// Fetch recommended Agent Profile templates, using built-in templates when offline
    #[serde(skip)]
    Templates,
    /// List Profiles and their availability for new helpers
    List,
    /// Read a Profile, including its full system prompt
    Show {
        #[arg(long)]
        profile_id: String,
    },
    /// List enabled clients
    Clients,
    /// List the models offered by a client
    Models {
        #[arg(long, value_name = "TYPE/KEY")]
        client: ProfileClient,
        /// Refresh the saved model catalog used for Profile validation
        #[arg(long)]
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        refresh: bool,
    },
    /// Create a shared Agent Profile
    #[command(after_help = CREATE_HELP)]
    Create {
        #[arg(long)]
        profile_id: String,
        #[arg(long, allow_hyphen_values = true)]
        name: String,
        #[arg(long, allow_hyphen_values = true)]
        description: String,
        #[arg(long, value_name = "TYPE/KEY")]
        client: ProfileClient,
        #[arg(long)]
        model: String,
        #[arg(long)]
        reasoning_effort: Option<String>,
        #[arg(long)]
        use_yolo: bool,
        #[arg(long, allow_hyphen_values = true)]
        system_prompt: Option<String>,
    },
    /// Change selected fields of a Profile
    #[command(group(ArgGroup::new("changes").args(["name", "description", "clear_description", "system_prompt", "clear_system_prompt", "model", "reasoning_effort", "clear_reasoning_effort", "use_yolo"]).required(true).multiple(true)))]
    Update {
        #[arg(long)]
        profile_id: String,
        #[arg(long, allow_hyphen_values = true)]
        name: Option<String>,
        #[arg(long, allow_hyphen_values = true, conflicts_with = "clear_description")]
        description: Option<String>,
        #[arg(long)]
        clear_description: bool,
        #[arg(
            long,
            allow_hyphen_values = true,
            conflicts_with = "clear_system_prompt"
        )]
        system_prompt: Option<String>,
        #[arg(long)]
        clear_system_prompt: bool,
        #[arg(long, value_name = "TYPE/KEY", requires = "model")]
        client: Option<ProfileClient>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, conflicts_with = "clear_reasoning_effort")]
        reasoning_effort: Option<String>,
        #[arg(long)]
        clear_reasoning_effort: bool,
        #[arg(long, action = clap::ArgAction::Set)]
        use_yolo: Option<bool>,
    },
    /// Delete a shared Profile
    Delete {
        #[arg(long)]
        profile_id: String,
    },
}

pub(crate) async fn run(command: ProfileCommand, json: bool) -> Result<(), String> {
    if matches!(command, ProfileCommand::Templates) {
        let vars = env::var("PONTIA_AUTH_ORIGIN")
            .into_iter()
            .map(|origin| ("PONTIA_AUTH_ORIGIN".into(), origin))
            .collect();
        let origin = pontia_config::auth_origin(&vars).map_err(|error| error.to_string())?;
        print!("{}", templates::load(&origin, json).await);
        return Ok(());
    }
    let config = pontia_config::AppConfig::from_env().map_err(|e| e.to_string())?;
    let (addr, token) = crate::command_output::local_credentials(&config)?;
    let session_id = env::var("PONTIA_SESSION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let request = reqwest::Client::new()
        .post(format!("http://{addr}/local/profiles"))
        .timeout(Duration::from_secs(30))
        .bearer_auth(token)
        .json(&serde_json::json!({"session_id": session_id, "command": command}));
    let data = crate::command_output::send(request).await?;
    crate::command_output::print_data(&data, json)
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    #[test]
    fn rejects_incomplete_or_conflicting_profile_updates() {
        for flags in [
            vec![],
            vec!["--client", "acp/grok"],
            vec!["--description", "x", "--clear-description"],
            vec!["--reasoning-effort", "low", "--clear-reasoning-effort"],
            vec!["--system-prompt", "x", "--clear-system-prompt"],
            vec!["--client", "acp", "--model", "m"],
            vec!["--client", "acp/", "--model", "m"],
        ] {
            let args = [
                &["pontia", "profile", "update", "--profile-id", "review"][..],
                &flags[..],
            ]
            .concat();
            assert!(crate::Cli::try_parse_from(&args).is_err(), "{args:?}");
        }
    }
}
