use super::*;
use crate::source::rules::{self, Mode, Rule, field};

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filters {
    rules: Vec<Rule>,
    match_mode: Mode,
    repos: Vec<String>,
    actions: Vec<String>,
    branches: Vec<String>,
    conclusions: Vec<String>,
    labels: Vec<String>,
    ignore_bots: Option<bool>,
    ignore_drafts: Option<bool>,
    ignore_prereleases: bool,
}
fn includes(list: &[String], value: &str) -> bool {
    list.is_empty() || list.iter().any(|v| v.eq_ignore_ascii_case(value))
}
impl Filters {
    pub(super) fn valid(&self) -> bool {
        rules::valid(&self.rules)
    }
}
impl Config {
    pub(super) fn matches(&self, event: &str, j: &Value) -> bool {
        let f = &self.filters;
        let text = |p: &str| field(j, p).and_then(Value::as_str).unwrap_or_default();
        let action = text("action");
        let workflow_only = self
            .events
            .iter()
            .all(|e| e.eq_ignore_ascii_case("workflow_run"));
        if !includes(&self.events, event)
            || (f.ignore_bots.unwrap_or(!workflow_only) && text("sender.type") == "Bot")
            || (!matches!(event, "installation" | "installation_repositories")
                && !includes(&f.repos, text("repository.full_name")))
            || (j.get("action").is_some()
                && !f.actions.iter().any(|a| {
                    if event == "pull_request" && a == "merged" {
                        merged(j)
                    } else {
                        a == action
                    }
                })
                && !f.actions.is_empty())
            || (matches!(event, "pull_request" | "release")
                && f.ignore_drafts.unwrap_or(true)
                && j[event]["draft"] == true)
            || (event == "release" && f.ignore_prereleases && j["release"]["prerelease"] == true)
            || (event == "workflow_run"
                && !f.conclusions.is_empty()
                && (action != "completed"
                    || !includes(&f.conclusions, text("workflow_run.conclusion"))))
        {
            return false;
        }
        if !f.branches.is_empty() {
            let branch = match event {
                "push" => text("ref").strip_prefix("refs/heads/"),
                "pull_request" | "pull_request_review" => Some(text("pull_request.base.ref")),
                "release" => Some(text("release.target_commitish")),
                "workflow_run" => Some(text("workflow_run.head_branch")),
                _ => None,
            };
            if (event == "push" && branch.is_none())
                || branch.is_some_and(|b| !f.branches.iter().any(|name| name == b))
            {
                return false;
            }
        }
        if matches!(event, "issues" | "issue_comment" | "pull_request")
            && !f.labels.is_empty()
            && !labels(j, event).any(|l| includes(&f.labels, l))
        {
            return false;
        }
        rules::matches(&f.rules, &f.match_mode, j)
    }
}
