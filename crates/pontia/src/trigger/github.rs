use super::*;

#[derive(Debug, Subcommand)]
pub(super) enum GithubCommand {
    /// List connected Apps and their app_record_id values
    Apps,
    /// Refresh authorized repositories and subscribed events from GitHub (local administrator only)
    Refresh {
        /// app_record_id from pontia trigger github apps
        app_id: String,
    },
    /// Replace the webhook URL for every rule using this App (local administrator only)
    Rotate {
        /// app_record_id from pontia trigger github apps
        app_id: String,
    },
    /// Disconnect a GitHub App from this device (local administrator only)
    Unlink {
        /// app_record_id from pontia trigger github apps
        app_id: String,
        /// Disable all referencing triggers and preserve their history
        #[arg(long)]
        force: bool,
    },
}

pub(super) const CONNECT: &str = "Connect a GitHub App in Dashboard at /triggers/new";

#[derive(Debug, Args, Default, PartialEq)]
pub(super) struct GithubFields {
    /// app_record_id from pontia trigger github apps (omit on create with one App)
    #[arg(long)]
    pub app_id: Option<String>,
    /// Subscribed event name, e.g. workflow_run (repeatable, required on create)
    #[arg(long)]
    pub event: Vec<String>,
    /// Repository in owner/repo form (repeatable)
    #[arg(long)]
    repo: Vec<String>,
    /// Event action, e.g. opened or merged for pull requests (repeatable)
    #[arg(long)]
    action: Vec<String>,
    /// Push branch, PR base, release target or workflow head branch (repeatable)
    #[arg(long)]
    branch: Vec<String>,
    /// Completed workflow_run conclusion, e.g. failure (repeatable)
    #[arg(long)]
    conclusion: Vec<String>,
    /// Issue, issue comment or pull request label (repeatable)
    #[arg(long)]
    label: Vec<String>,
    /// Skip Bot senders (default true unless all events are workflow_run)
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_bots: Option<bool>,
    /// Skip draft pull requests and releases (default true)
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_drafts: Option<bool>,
    /// Skip prereleases (default false)
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_prereleases: Option<bool>,
    /// JSON array of payload filters, e.g. [{"path":"sender.login","op":"eq","value":"alice"}].
    /// Operators are eq, ne, in, not_in, prefix, contains and exists (omit value for exists)
    #[arg(long, value_parser = parse_rules)]
    rules: Option<Value>,
}

fn parse_rules(raw: &str) -> Result<Value, String> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_array)
        .ok_or_else(|| "Expected a JSON array of GitHub filter rules".into())
}

impl GithubFields {
    pub fn select(&mut self, apps: &Value) -> Result<(), String> {
        self.app_id = Some(
            match apps.as_array().ok_or("Invalid GitHub App list")?.as_slice() {
                [] => return Err(CONNECT.into()),
                [app] => app["app_record_id"]
                    .as_str()
                    .ok_or("Missing GitHub App ID")?
                    .into(),
                _ => return Err("Specify --app-id from 'pontia trigger github apps'".into()),
            },
        );
        Ok(())
    }

    pub fn apply(self, config: &mut Value, mode: Option<String>) {
        if let Some(id) = self.app_id {
            config["app_id"] = json!(id);
        }
        if !self.event.is_empty() {
            config["events"] = json!(self.event);
        }
        for (key, values) in [
            ("repos", self.repo),
            ("actions", self.action),
            ("branches", self.branch),
            ("conclusions", self.conclusion),
            ("labels", self.label),
        ] {
            if !values.is_empty() {
                config["filters"][key] = json!(values);
            }
        }
        for (key, value) in [
            ("ignore_bots", self.ignore_bots),
            ("ignore_drafts", self.ignore_drafts),
            ("ignore_prereleases", self.ignore_prereleases),
        ] {
            if let Some(value) = value {
                config["filters"][key] = json!(value);
            }
        }
        if let Some(mode) = mode {
            config["filters"]["match_mode"] = json!(mode);
        }
        if let Some(rules) = self.rules {
            config["filters"]["rules"] = rules;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_selection_requires_exactly_one_connection() {
        let mut fields = GithubFields::default();
        assert_eq!(fields.select(&json!([])).unwrap_err(), CONNECT);
        let app = json!({"app_record_id":"demo"});
        assert!(
            fields
                .select(&json!([app, app]))
                .unwrap_err()
                .contains("--app-id")
        );
        fields.select(&json!([app])).unwrap();
        assert_eq!(fields.app_id.as_deref(), Some("demo"));
    }

    #[test]
    fn editing_events_preserves_unrelated_filters() {
        let mut config = json!({"app_id":"demo","events":["issues"],"filters":{"labels":["bug"],"ignore_bots":true}});
        let fields = GithubFields {
            event: vec!["pull_request".into(), "issues".into()],
            rules: Some(parse_rules(r#"[{"path":"action","op":"exists"}]"#).unwrap()),
            ..Default::default()
        };
        fields.apply(&mut config, None);
        assert_eq!(config["app_id"], "demo");
        assert_eq!(config["events"], json!(["pull_request", "issues"]));
        assert_eq!(config["filters"]["labels"], json!(["bug"]));
        assert_eq!(config["filters"]["ignore_bots"], true);
        assert_eq!(config["filters"]["rules"][0]["path"], "action");
        assert!(parse_rules("{}").is_err());
    }
}
