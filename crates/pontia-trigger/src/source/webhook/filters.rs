use super::*;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filters {
    events: Vec<String>,
    event_field: Option<String>,
    rules: Vec<Rule>,
    match_mode: Mode,
    repos: Vec<String>,
    actions: Vec<String>,
    branches: Vec<String>,
    conclusions: Vec<String>,
    labels: Vec<String>,
    ignore_bots: Option<bool>,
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
            && self
                .event_field
                .as_ref()
                .is_none_or(|v| valid_path(v) && !v.contains('.'))
    }
    pub(super) fn event<'a>(&self, github: bool, h: &'a HeaderMap, json: &'a Value) -> &'a str {
        if github {
            header(h, "x-github-event")
        } else {
            header(h, "x-webhook-event")
                .or_else(|| header(h, "x-gitlab-event"))
                .or_else(|| json.get(self.event_field.as_deref()?)?.as_str())
        }
        .unwrap_or("")
    }
    pub(super) fn matches(&self, github: bool, event: &str, json: &Value) -> bool {
        if !includes(&self.events, event) {
            return false;
        }
        if github {
            let text = |path: &str| field(json, path).and_then(Value::as_str).unwrap_or("");
            if self.ignore_bots.unwrap_or(true) && text("sender.type") == "Bot"
                || !includes(&self.repos, text("repository.full_name"))
                || !includes(&self.actions, text("action"))
                || !includes(&self.conclusions, text("workflow_run.conclusion"))
                || !["ref", "pull_request.base.ref", "workflow_run.head_branch"]
                    .iter()
                    .any(|p| includes(&self.branches, text(p).trim_start_matches("refs/heads/")))
                || (!self.labels.is_empty()
                    && !["issue.labels", "pull_request.labels"]
                        .iter()
                        .filter_map(|p| field(json, p)?.as_array())
                        .flatten()
                        .any(|v| {
                            v["name"]
                                .as_str()
                                .is_some_and(|s| includes(&self.labels, s))
                        }))
            {
                return false;
            }
        }
        self.rules.is_empty()
            || match self.match_mode {
                Mode::All => self.rules.iter().all(|r| r.matches(json)),
                Mode::Any => self.rules.iter().any(|r| r.matches(json)),
            }
    }
}
