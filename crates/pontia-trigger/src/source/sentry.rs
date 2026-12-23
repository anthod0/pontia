use super::*;
use axum::http::HeaderMap;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fmt::Write;
use verification::{Encoding, Verified};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    secret_name: String,
}

impl Config {
    fn secret(&self, store: Option<&dyn TriggerSecretStore>) -> Verified<Vec<u8>> {
        verification::secret(store.ok_or("missing secret store")?, &self.secret_name)
    }

    pub(super) fn verify(
        &self,
        store: Option<&dyn TriggerSecretStore>,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Verified<()> {
        verification::hmac_sha256(
            &self.secret(store)?,
            headers,
            body,
            "sentry-hook-signature",
            "",
            &Encoding::Hex,
        )
    }
}

pub(super) struct Event<'a> {
    resource: &'a str,
    action: &'a str,
    request_id: Option<&'a str>,
    body: &'a Value,
}

impl<'a> Event<'a> {
    pub(super) fn parse(headers: &'a HeaderMap, body: &'a Value) -> Verified<Self> {
        let header = |name| -> Verified<Option<&str>> {
            Ok(verification::header(headers, name)?
                .map(str::trim)
                .filter(|v| !v.is_empty()))
        };
        Ok(Self {
            resource: header("sentry-hook-resource")?.ok_or("missing Sentry resource")?,
            action: body["action"]
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or("invalid Sentry action")?,
            request_id: header("request-id")?,
            body,
        })
    }

    pub(super) fn key(&self, body: &[u8]) -> String {
        match self.request_id {
            Some(id) => format!("sentry:request:{id}"),
            None => format!("sentry:body:{:x}", Sha256::digest(body)),
        }
    }

    pub(super) fn summary(&self) -> String {
        format!("Sentry {:.80} {:.40}", self.resource, self.action)
    }

    pub(super) fn render(&self) -> (usize, String) {
        let prefix = "Sentry webhook\n";
        let mut text = format!(
            "{prefix}Resource: {:.80}\nAction: {:.80}",
            self.resource, self.action
        );
        if let Some(id) = self.request_id {
            write!(text, "\nRequest ID: {id:.128}").unwrap();
        }
        let data = &self.body["data"];
        let item = match self.resource {
            "event_alert" => &data["event"],
            "issue" | "metric_alert" | "error" => &data[self.resource],
            _ => &Value::Null,
        };
        let mut field = |label: &str, values: &[&Value]| {
            for value in values {
                match value {
                    Value::String(v) if !v.is_empty() => {
                        write!(text, "\n{label}: {v:.512}").unwrap()
                    }
                    Value::Number(v) => write!(text, "\n{label}: {v}").unwrap(),
                    _ => continue,
                }
                break;
            }
        };
        let project = &item["project"];
        field(
            "Project",
            &[
                &data["project_slug"],
                &project["slug"],
                &project["name"],
                &project["id"],
                project,
                &item["projects"][0],
                &data["project"]["slug"],
                &data["project"],
            ],
        );
        let actor = &self.body["actor"];
        field("Actor", &[&actor["name"], &actor["id"]]);
        match self.resource {
            "issue" => {
                field("Issue ID", &[&item["id"]]);
                field("Short ID", &[&item["shortId"]]);
                field("Title", &[&item["title"]]);
                field("Status", &[&item["status"]]);
                field("Level", &[&item["level"]]);
                field("URL", &[&item["web_url"], &item["permalink"], &item["url"]]);
            }
            "event_alert" | "error" => {
                if self.resource == "event_alert" {
                    field("Rule", &[&data["triggered_rule"]]);
                }
                field("Event ID", &[&item["event_id"]]);
                field("Issue ID", &[&item["issue_id"]]);
                field("Title", &[&item["title"], &item["message"]]);
                field("Level", &[&item["level"]]);
                field("URL", &[&item["web_url"], &item["url"]]);
            }
            "metric_alert" => {
                field("Alert ID", &[&item["id"]]);
                field("Rule", &[&item["alert_rule"]["name"]]);
                field("Title", &[&data["description_title"], &item["title"]]);
                field("Status", &[&item["status"]]);
                field("Description", &[&data["description_text"]]);
                field("URL", &[&data["web_url"]]);
            }
            "comment" => {
                field("Issue ID", &[&data["issue_id"]]);
                field("Comment ID", &[&data["comment_id"]]);
                field("Comment", &[&data["comment"]]);
            }
            _ => {}
        }
        (prefix.len(), text)
    }
}

pub(crate) struct Sentry;
impl SourceProvider for Sentry {
    fn kind(&self) -> &'static str {
        "sentry"
    }
    fn schedule(&self) -> SourceSchedule {
        SourceSchedule::Push
    }
    fn default_cooldown_sec(&self) -> u32 {
        0
    }
    fn normalize_config<'a>(
        &'a self,
        raw: &'a Value,
        ctx: &'a ConfigContext<'a>,
    ) -> Task<'a, Value> {
        Box::pin(async move {
            let config: Config = serde_json::from_value(raw.clone())
                .map_err(|_| Error::Domain("invalid Sentry configuration".into()))?;
            if !config.secret_name.is_empty() {
                config
                    .secret(ctx.secrets)
                    .map_err(|e| Error::Domain(e.into()))?;
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("Sentry is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let sample = ctx.evaluation.unwrap_or_else(|| {
                json!({
                    "headers":{"sentry-hook-resource":"issue","request-id":"preview"},
                    "body":{"action":"created","data":{"issue":{
                        "shortId":"WEB-42","title":"TypeError: undefined is not a function",
                        "project":{"slug":"web"},"status":"unresolved","level":"error"
                    }},"actor":{"name":"Sentry"}}
                })
            });
            let headers = webhook::sample_headers(&sample)?;
            let event =
                Event::parse(&headers, &sample["body"]).map_err(|e| Error::Domain(e.into()))?;
            let (metadata_len, raw_body) = event.render();
            Ok(DryRunResult {
                evaluation: json!({"metadata_len":metadata_len,"text":raw_body}),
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
                summary: "Sentry test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}
