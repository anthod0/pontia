use super::*;

#[derive(Debug, Subcommand)]
pub(super) enum GithubCommand {
    /// List connected GitHub Apps
    Apps,
    /// Refresh authorized repositories and subscribed events from GitHub
    Refresh { app_id: String },
    /// Extend the URL lifetime while retaining the hook ID
    Renew { app_id: String },
    /// Revoke the old URL for every rule using this App
    Rotate { app_id: String },
    /// Disconnect a GitHub App from this device
    Unlink {
        app_id: String,
        /// Disable all referencing triggers and preserve their history
        #[arg(long)]
        force: bool,
    },
}

pub(super) const CONNECT: &str = "Connect a GitHub App in Dashboard at /triggers/new";

#[derive(Debug, Args, Default, PartialEq)]
pub(super) struct GithubFields {
    #[arg(long)]
    pub app_id: Option<String>,
    #[arg(long)]
    pub event: Vec<String>,
    #[arg(long)]
    repo: Vec<String>,
    #[arg(long)]
    action: Vec<String>,
    #[arg(long)]
    branch: Vec<String>,
    #[arg(long)]
    conclusion: Vec<String>,
    #[arg(long)]
    label: Vec<String>,
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_bots: Option<bool>,
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_drafts: Option<bool>,
    #[arg(long, num_args=0..=1, default_missing_value="true")]
    ignore_prereleases: Option<bool>,
    /// Advanced GitHub filter rules as a JSON array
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
