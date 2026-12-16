use super::*;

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
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    All,
    Any,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    path: String,
    op: Op,
    #[serde(default, deserialize_with = "operand")]
    value: Option<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    Eq,
    Ne,
    In,
    NotIn,
    Prefix,
    Contains,
    Exists,
}

pub(super) fn valid_path(path: &str) -> bool {
    path.split('.').count() <= 8
        && path.split('.').all(|key| {
            !key.is_empty()
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
}
pub(super) fn field<'a>(json: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(json, |v, k| v.get(k))
}
fn includes(list: &[String], value: &str) -> bool {
    list.is_empty() || list.iter().any(|v| v.eq_ignore_ascii_case(value))
}
// Preserve an explicit JSON null while rejecting an omitted operand.
fn operand<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
impl Rule {
    fn matches(&self, json: &Value) -> bool {
        let Some(v) = field(json, &self.path) else {
            return false;
        };
        let Some(value) = &self.value else {
            return matches!(self.op, Op::Exists);
        };
        let pair = v.as_str().zip(value.as_str());
        match self.op {
            Op::Exists => true,
            Op::Eq => v == value,
            Op::Ne => v != value,
            Op::In | Op::NotIn => value
                .as_array()
                .is_some_and(|a| a.contains(v) == matches!(self.op, Op::In)),
            Op::Prefix => pair.is_some_and(|(a, b)| a.starts_with(b)),
            Op::Contains => {
                pair.is_some_and(|(a, b)| a.to_lowercase().contains(&b.to_lowercase()))
                    || v.as_array().is_some_and(|a| {
                        a.iter().any(|item| {
                            item == value
                                || item
                                    .as_str()
                                    .zip(value.as_str())
                                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                        })
                    })
            }
        }
    }
}
impl Filters {
    pub(super) fn valid(&self) -> bool {
        self.rules.len() <= 16
            && self.rules.iter().all(|r| {
                valid_path(&r.path)
                    && match r.op {
                        Op::In | Op::NotIn => r.value.as_ref().is_some_and(Value::is_array),
                        Op::Prefix => r.value.as_ref().is_some_and(Value::is_string),
                        Op::Exists => true,
                        _ => r.value.is_some(),
                    }
            })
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
        f.rules.is_empty()
            || match f.match_mode {
                Mode::All => f.rules.iter().all(|r| r.matches(j)),
                Mode::Any => f.rules.iter().any(|r| r.matches(j)),
            }
    }
}
