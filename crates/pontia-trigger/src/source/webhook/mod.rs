mod auth;
pub(crate) mod ingress;
mod render;
mod routes;
mod secrets;
mod worker;

use super::*;
pub(crate) use auth::Auth;
use axum::http::HeaderMap;
pub use routes::WebhookRoute;
pub use secrets::FileSecrets;
use serde_json::json;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    preset: Preset,
    auth: Auth,
    #[serde(default)]
    dedup: Dedup,
    #[serde(default)]
    format: render::Format,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Preset {
    Generic,
    Github,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Dedup {
    mode: DedupMode,
    window_sec: Option<u32>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DedupMode {
    #[default]
    Header,
    BodyHash,
    None,
}

pub(crate) fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name)?.to_str().ok().filter(|v| !v.is_empty())
}
impl Config {
    fn github(&self) -> bool {
        matches!(self.preset, Preset::Github)
    }
    fn event<'a>(&self, h: &'a HeaderMap) -> &'a str {
        if self.github() {
            header(h, "x-github-event")
        } else {
            header(h, "x-webhook-event").or_else(|| header(h, "x-gitlab-event"))
        }
        .unwrap_or("")
    }
    fn delivery<'a>(&self, h: &'a HeaderMap) -> Option<(&'static str, &'a str)> {
        if matches!(self.auth, Auth::StandardWebhooks { .. }) {
            return Some(("sw", header(h, "webhook-id")?));
        }
        if self.github() {
            return Some(("gh", header(h, "x-github-delivery")?));
        }
        ["x-webhook-delivery", "webhook-id", "x-gitlab-event-uuid"]
            .iter()
            .find_map(|name| Some(("hdr", header(h, name)?)))
    }
    fn key(&self, h: &HeaderMap, body: &[u8], now: i64) -> Option<String> {
        match self.dedup.mode {
            DedupMode::None => return None,
            DedupMode::Header => {
                if let Some((prefix, id)) = self.delivery(h) {
                    return Some(format!("wh:{prefix}:{id}"));
                }
            }
            DedupMode::BodyHash => {}
        }
        Some(format!(
            "wh:body:{:x}:{}",
            Sha256::digest(body),
            now.div_euclid(self.dedup.window_sec.unwrap_or(60).into())
        ))
    }
    fn preview(&self, sample: Option<Value>) -> Result<DryRunResult> {
        let sample=sample.unwrap_or_else(||if self.github(){
            json!({"headers":{"x-github-event":"issues"},"body":{"action":"opened","issue":{"title":"Example issue"}}})
        }else{
            json!({"headers":{"x-webhook-event":"deploy.failed"},"body":{"env":"production"}})
        });
        let mut h = HeaderMap::new();
        if let Some(headers) = sample["headers"].as_object() {
            for (name, value) in headers {
                let invalid = || Error::Domain("invalid sample header".into());
                h.insert(
                    axum::http::HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?,
                    value
                        .as_str()
                        .ok_or_else(invalid)?
                        .parse()
                        .map_err(|_| invalid())?,
                );
            }
        }
        let body = &sample["body"];
        let event = self.event(&h);
        let (metadata_len, raw_body) = self.render(&h, &[], body, event);
        Ok(DryRunResult {
            evaluation: json!({"metadata_len":metadata_len,"text":raw_body}),
            raw_body,
        })
    }
}

pub(crate) struct Webhook;
impl SourceProvider for Webhook {
    fn kind(&self) -> &'static str {
        "webhook"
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
            let invalid = || Error::Domain("invalid webhook configuration".into());
            let cfg: Config = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
            if !cfg.format.valid() || !(10..=86400).contains(&cfg.dedup.window_sec.unwrap_or(60)) {
                return Err(invalid());
            }
            cfg.auth.validate(ctx.secrets)?;
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("webhook is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            serde_json::from_value::<Config>(ctx.row.source_config.0.clone())?
                .preview(ctx.evaluation)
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
                summary: "Webhook test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_delivery_falls_back_to_a_time_bucket() {
        let mut headers = HeaderMap::new();
        let cfg: Config = serde_json::from_value(
            json!({"preset":"generic","auth":{"mode":"hmac_sha256","secret_name":"key"}}),
        )
        .unwrap();
        assert_eq!(cfg.key(&headers, b"{}", 60), cfg.key(&headers, b"{}", 119));
        assert_ne!(cfg.key(&headers, b"{}", 119), cfg.key(&headers, b"{}", 120));
        headers.insert("webhook-id", "stable".parse().unwrap());
        assert_eq!(
            cfg.key(&headers, b"{}", 119),
            cfg.key(&headers, b"other", 120)
        );
    }
}
