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
            "linear-signature",
            "",
            &Encoding::Hex,
        )
    }
}

pub(super) fn key(headers: &HeaderMap, body: &[u8]) -> Verified<String> {
    Ok(match verification::header(headers, "linear-delivery")? {
        Some(id) => format!("linear:delivery:{id}"),
        None => format!("linear:body:{:x}", Sha256::digest(body)),
    })
}

pub(super) fn fresh(body: &Value, now: Timestamp) -> bool {
    body.get("webhookTimestamp").is_none_or(|time| {
        time.as_i64()
            .is_some_and(|ms| now.as_millisecond().abs_diff(ms) <= 60_000)
    })
}

pub(super) struct Event<'a> {
    kind: &'a str,
    action: &'a str,
    body: &'a Value,
}

impl<'a> Event<'a> {
    pub(super) fn parse(body: &'a Value) -> Option<Self> {
        let kind = body["type"].as_str()?.trim();
        let action = body["action"].as_str()?.trim();
        (!kind.is_empty() && !action.is_empty()).then_some(Self { kind, action, body })
    }

    pub(super) fn summary(&self) -> String {
        format!("Linear {:.80} {:.40}", self.kind, self.action)
    }

    pub(super) fn render(&self) -> (usize, String) {
        let prefix = "Linear webhook\n";
        let mut text = format!("{prefix}{}", self.summary());
        let data = &self.body["data"];
        let actor = &self.body["actor"];
        for (label, field) in [
            (
                "Identifier",
                data["identifier"].as_str().or(data["id"].as_str()),
            ),
            ("Title", data["title"].as_str().or(data["name"].as_str())),
            ("URL", self.body["url"].as_str().or(data["url"].as_str())),
            ("Actor", actor["name"].as_str().or(actor["id"].as_str())),
            ("Body", data["body"].as_str()),
        ] {
            if let Some(value) = field {
                write!(text, "\n{label}: {value:.512}").unwrap();
            }
        }
        (prefix.len(), text)
    }
}

pub(crate) struct Linear;
impl SourceProvider for Linear {
    fn kind(&self) -> &'static str {
        "linear"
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
                .map_err(|_| Error::Domain("invalid Linear configuration".into()))?;
            if !config.secret_name.is_empty() {
                config
                    .secret(ctx.secrets)
                    .map_err(|e| Error::Domain(e.into()))?;
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("Linear is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let sample = ctx.evaluation.unwrap_or_else(|| json!({"body":{
                "type":"Issue","action":"create","data":{"identifier":"ENG-42","title":"Fix login"},
                "url":"https://linear.app/example/issue/ENG-42","actor":{"name":"Alex"}
            }}));
            let event = Event::parse(&sample["body"])
                .ok_or_else(|| Error::Domain("invalid Linear event".into()))?;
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
                summary: "Linear test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}
