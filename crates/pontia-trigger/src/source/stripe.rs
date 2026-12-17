use super::*;
use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use std::fmt::Write;
use verification::Verified;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    secret_name: String,
}

// Stripe assigns the signing secret after the user registers the URL.
pub(crate) fn require_secret(kind: &str, cfg: &Value) -> Result<()> {
    if kind == "stripe" && cfg["secret_name"] == "" {
        return Err(Error::Domain("Stripe signing secret required".into()));
    }
    Ok(())
}

impl Config {
    fn key(&self, store: Option<&dyn TriggerSecretStore>) -> Verified<Vec<u8>> {
        verification::secret(store.ok_or("missing secret store")?, &self.secret_name)
    }

    pub(super) fn verify(
        &self,
        store: Option<&dyn TriggerSecretStore>,
        h: &HeaderMap,
        body: &[u8],
        now: i64,
    ) -> Verified<()> {
        let header =
            verification::single_value(h, "stripe-signature")?.ok_or("missing signature")?;
        let fields = header.split(',').filter_map(|s| s.trim().split_once('='));
        let mut timestamps = fields.clone().filter_map(|(k, v)| (k == "t").then_some(v));
        let time = timestamps.next().ok_or("missing timestamp")?;
        if timestamps.next().is_some()
            || now.abs_diff(time.parse().map_err(|_| "invalid timestamp")?) > 300
        {
            return Err("invalid or expired timestamp");
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key(store)?).unwrap();
        mac.update(time.as_bytes());
        mac.update(b".");
        mac.update(body);
        let valid = fields.filter(|(k, _)| *k == "v1").any(|(_, v)| {
            let mut sig = [0; 32];
            hex::decode_to_slice(v, &mut sig).is_ok() && mac.clone().verify_slice(&sig).is_ok()
        });
        valid.then_some(()).ok_or("invalid signature")
    }
}

#[derive(Deserialize)]
pub(super) struct Event {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    livemode: bool,
    data: Option<Value>,
    related_object: Option<Value>,
}

impl Event {
    pub(super) fn parse(value: Value) -> Result<Self> {
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(|e| !e.id.trim().is_empty() && !e.kind.trim().is_empty())
            .ok_or_else(|| Error::Domain("invalid Stripe event".into()))
    }
    pub(super) fn key(&self) -> String {
        format!("stripe:{}", self.id)
    }
    pub(super) fn summary(&self) -> String {
        format!("Stripe {:.120}", self.kind)
    }
    pub(super) fn render(&self) -> (usize, String) {
        let prefix = "Stripe event\n";
        let mode = if self.livemode { "live" } else { "test" };
        let mut text = format!("{prefix}{:.160} · {:.128} ({mode})", self.kind, self.id);
        let obj = self
            .data
            .as_ref()
            .and_then(|v| v.get("object"))
            .or(self.related_object.as_ref());
        if let Some(obj) = obj {
            for field in [
                "object",
                "type",
                "id",
                "status",
                "amount",
                "amount_total",
                "amount_paid",
                "amount_due",
                "currency",
                "customer",
            ] {
                let mut v = &obj[field];
                if field == "customer" && v.is_object() {
                    v = &v["id"];
                }
                if let Some(s) = v.as_str() {
                    write!(text, "\n{field}: {s:.128}").unwrap();
                } else if v.is_number() {
                    write!(text, "\n{field}: {v}").unwrap();
                }
            }
        }
        (prefix.len(), text)
    }
}

pub(crate) struct Stripe;
impl SourceProvider for Stripe {
    fn kind(&self) -> &'static str {
        "stripe"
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
                .map_err(|_| Error::Domain("invalid Stripe configuration".into()))?;
            if !cfg.secret_name.is_empty() {
                cfg.key(ctx.secrets).map_err(|e| Error::Domain(e.into()))?;
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("Stripe is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let sample = ctx
                .evaluation
                .map(|mut sample| sample["body"].take())
                .unwrap_or_else(|| {
                    json!({
                        "id":"evt_example",
                        "type":"payment_intent.succeeded",
                        "livemode":false,
                        "data":{"object":{
                            "object":"payment_intent","id":"pi_example",
                            "amount":2500,"currency":"usd","customer":"cus_example"
                        }}
                    })
                });
            let (metadata_len, raw_body) = Event::parse(sample)?.render();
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
                summary: "Stripe test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}
