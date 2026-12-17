use super::*;
use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fmt::Write;
use verification::Verified;

const TOLERANCE_SEC: u64 = 5;
const PREFIX: &str = "Paddle Billing\n";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    secret_name: String,
}

impl Config {
    fn key(&self, store: Option<&dyn TriggerSecretStore>) -> Verified<Vec<u8>> {
        verification::secret(store.ok_or("missing secret store")?, &self.secret_name)
    }

    pub(super) fn verify(
        &self,
        store: Option<&dyn TriggerSecretStore>,
        headers: &HeaderMap,
        body: &[u8],
        now: i64,
    ) -> Verified<()> {
        let header =
            verification::header(headers, "paddle-signature")?.ok_or("missing signature")?;
        let parts = header.split(';').map(str::trim);
        let mut timestamps = parts.clone().filter_map(|s| s.strip_prefix("ts="));
        let ts = timestamps.next().ok_or("missing timestamp")?;
        if timestamps.next().is_some() || !ts.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid timestamp");
        }
        if now.abs_diff(ts.parse().map_err(|_| "invalid timestamp")?) > TOLERANCE_SEC {
            return Err("timestamp outside tolerance");
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key(store)?).unwrap();
        mac.update(ts.as_bytes());
        mac.update(b":");
        mac.update(body);
        for sig in parts.filter_map(|s| s.strip_prefix("h1=")) {
            if let Ok(bytes) = hex::decode(sig)
                && mac.clone().verify_slice(&bytes).is_ok()
            {
                return Ok(());
            }
        }
        Err("invalid signature")
    }
}

#[derive(Deserialize)]
pub(super) struct Event {
    pub(super) event_type: String,
    event_id: Option<String>,
    notification_id: Option<String>,
    occurred_at: Option<String>,
    data: serde_json::Map<String, Value>,
}

impl Event {
    pub(super) fn parse(value: Value) -> Result<Self> {
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(|e| !e.event_type.trim().is_empty())
            .ok_or_else(|| Error::Domain("invalid Paddle event".into()))
    }

    pub(super) fn key(&self, body: &[u8]) -> String {
        if let Some(id) = self.event_id.as_deref().filter(|s| !s.is_empty()) {
            format!("paddle:event:{id}")
        } else if let Some(id) = self.notification_id.as_deref().filter(|s| !s.is_empty()) {
            format!("paddle:notification:{id}")
        } else {
            format!("paddle:body:{:x}", Sha256::digest(body))
        }
    }

    pub(super) fn render(&self) -> (usize, String) {
        let mut text = format!("{PREFIX}event_type: {:.120}\n", self.event_type);
        for (label, value) in [
            ("event_id", &self.event_id),
            ("notification_id", &self.notification_id),
            ("occurred_at", &self.occurred_at),
        ] {
            if let Some(value) = value {
                writeln!(text, "{label}: {value:.100}").unwrap();
            }
        }
        for field in [
            "id",
            "status",
            "amount",
            "currency_code",
            "customer_id",
            "email",
            "subscription_id",
            "transaction_id",
        ] {
            if let Some(value) = self.data.get(field) {
                match value {
                    Value::String(v) => writeln!(text, "{field}: {v:.160}").unwrap(),
                    Value::Number(v) => writeln!(text, "{field}: {v}").unwrap(),
                    _ => {}
                }
            }
        }
        if let Some(total) = self
            .data
            .get("details")
            .and_then(|d| d["totals"]["total"].as_str())
        {
            writeln!(text, "total: {total:.64}").unwrap();
        }
        (PREFIX.len(), text)
    }
}

pub(crate) struct Paddle;
impl SourceProvider for Paddle {
    fn kind(&self) -> &'static str {
        "paddle"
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
            let cfg: Config = serde_json::from_value(raw.clone())
                .map_err(|_| Error::Domain("invalid Paddle configuration".into()))?;
            if !cfg.secret_name.is_empty() {
                cfg.key(ctx.secrets).map_err(|e| Error::Domain(e.into()))?;
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("Paddle is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let body = ctx.evaluation.map(|mut sample|sample["body"].take()).unwrap_or_else(||json!({
                "event_type":"transaction.completed","event_id":"evt_example","occurred_at":stamp(ctx.now),
                "data":{"id":"txn_example","status":"completed","customer_id":"ctm_example","currency_code":"USD","details":{"totals":{"total":"2500"}}}
            }));
            let (metadata_len, raw_body) = Event::parse(body)?.render();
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
                summary: "Paddle test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}
