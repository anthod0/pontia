mod apps;
mod filters;
mod ingress;
mod manifest;
mod orgs;
mod refresh;
mod render;
use super::*;
pub use apps::{GithubApp, UnlinkError};
pub use manifest::{ManifestRequest, ManifestSession};
pub use orgs::{GithubOrg, github_orgs};
use serde_json::json;
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};

type Installations = BTreeMap<u64, BTreeSet<String>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    app_id: String,
    events: Vec<String>,
    #[serde(default)]
    filters: filters::Filters,
}
fn merged(j: &Value) -> bool {
    j["action"] == "closed" && j["pull_request"]["merged"] == true
}
fn labels<'a>(j: &'a Value, event: &str) -> impl Iterator<Item = &'a str> {
    let object = if event == "pull_request" {
        "pull_request"
    } else {
        "issue"
    };
    j[object]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["name"].as_str())
}

pub(crate) async fn require_app(db: &mut SqliteConnection, kind: &str, cfg: &Value) -> Result<()> {
    if kind == "github"
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM github_apps WHERE app_record_id=?)",
        )
        .bind(cfg["app_id"].as_str())
        .fetch_one(db)
        .await?
    {
        return Err(Error::Domain("unknown GitHub app".into()));
    }
    Ok(())
}
pub(crate) struct GithubProvider;
impl SourceProvider for GithubProvider {
    fn kind(&self) -> &'static str {
        "github"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Push
    }
    fn default_cooldown_sec(&self) -> u32 {
        0
    }
    fn normalize_config<'a>(&'a self, raw: &'a Value, _: &'a ConfigContext<'a>) -> Task<'a, Value> {
        Box::pin(async move {
            let invalid = || Error::Domain("invalid GitHub configuration".into());
            let cfg: Config = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
            if cfg.app_id.trim().is_empty()
                || cfg.events.is_empty()
                || cfg.events.iter().any(|e| e.trim().is_empty())
                || !cfg.filters.valid()
            {
                return Err(invalid());
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("GitHub is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let cfg: Config = serde_json::from_value(ctx.row.source_config.0.clone())?;
            let sample = ctx.evaluation.unwrap_or_else(|| example(&cfg.events[0]));
            let event = sample["headers"]["x-github-event"]
                .as_str()
                .ok_or_else(|| Error::Domain("missing GitHub event".into()))?
                .to_ascii_lowercase();
            let body = &sample["body"];
            let (metadata_len, raw_body) = render::render(&event, body);
            Ok(DryRunResult {
                evaluation: json!({"matched":cfg.matches(&event,body),"metadata_len":metadata_len,"text":raw_body}),
                raw_body,
            })
        })
    }
    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent> {
        Box::pin(async move {
            let payload = ctx
                .evaluation
                .ok_or_else(|| Error::Domain("missing preview".into()))?;
            Ok(EmittedEvent {
                kind: "test",
                dedup_key: None,
                summary: "GitHub test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}

fn example(event: &str) -> Value {
    let mut body = json!({
        "repository":{"full_name":"example/project"},
        "sender":{"login":"octocat"},
        "action":"opened"
    });
    match event.to_ascii_lowercase().as_str() {
        "workflow_run" => {
            body["action"] = json!("completed");
            body["workflow_run"] = json!({"name":"CI","head_branch":"main","conclusion":"failure","run_number":42,"run_attempt":1});
        }
        "pull_request" | "pull_request_review" => {
            body["pull_request"] = json!({"number":1,"title":"Example PR","head":{"ref":"feature"},"base":{"ref":"main"}});
            if event.eq_ignore_ascii_case("pull_request_review") {
                body["action"] = json!("submitted");
                body["review"] = json!({"state":"approved"});
            }
        }
        "push" => {
            body.as_object_mut().unwrap().remove("action");
            body["ref"] = json!("refs/heads/main");
        }
        "release" => {
            body["action"] = json!("published");
            body["release"] = json!({"name":"Example","tag_name":"v1","target_commitish":"main"});
        }
        _ => {
            body["issue"] = json!({"number":1,"title":"Example issue"});
            if event.eq_ignore_ascii_case("issue_comment") {
                body["action"] = json!("created");
                body["comment"] = json!({"body":"Example comment"});
            }
        }
    }
    json!({"headers":{"x-github-event":event},"body":body})
}
#[cfg(test)]
mod tests;
