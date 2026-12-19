use super::*;
use axum::http::HeaderMap;
use serde_json::json;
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
            "x-shopify-hmac-sha256",
            "",
            &Encoding::Base64,
        )
    }
}

pub(super) struct Event<'a> {
    pub delivery: &'a str,
    topic: &'a str,
    shop: &'a str,
    body: &'a Value,
}

impl<'a> Event<'a> {
    pub(super) fn parse(headers: &'a HeaderMap, body: &'a Value) -> Verified<Self> {
        let required = |name| verification::header(headers, name)?.ok_or("missing Shopify header");
        if !body.is_object() {
            return Err("invalid Shopify payload");
        }
        Ok(Self {
            delivery: required("x-shopify-webhook-id")?,
            topic: required("x-shopify-topic")?,
            shop: required("x-shopify-shop-domain")?,
            body,
        })
    }

    pub(super) fn summary(&self) -> String {
        format!("Shopify {:.80} · {:.100}", self.topic, self.shop)
    }

    pub(super) fn render(&self) -> (usize, String) {
        let prefix = "Shopify webhook\n";
        let mut text = format!(
            "{prefix}{}\nWebhook ID: {:.128}",
            self.summary(),
            self.delivery
        );
        for (label, field) in [
            ("ID", "id"),
            ("Name", "name"),
            ("Title", "title"),
            ("Total", "total_price"),
            ("Currency", "currency"),
            ("Payment", "financial_status"),
            ("Fulfillment", "fulfillment_status"),
        ] {
            match &self.body[field] {
                Value::String(v) => write!(text, "\n{label}: {v:.256}").unwrap(),
                Value::Number(v) => write!(text, "\n{label}: {v}").unwrap(),
                _ => {}
            }
        }
        (prefix.len(), text)
    }
}

pub(crate) struct Shopify;
impl SourceProvider for Shopify {
    fn kind(&self) -> &'static str {
        "shopify"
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
                .map_err(|_| Error::Domain("invalid Shopify configuration".into()))?;
            if !config.secret_name.is_empty() {
                config
                    .secret(ctx.secrets)
                    .map_err(|e| Error::Domain(e.into()))?;
            }
            Ok(raw.clone())
        })
    }
    fn evaluate_poll<'a>(&'a self, _: PollContext<'a>) -> Task<'a, PollDecision> {
        Box::pin(async { Err(Error::Domain("Shopify is push only".into())) })
    }
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult> {
        Box::pin(async move {
            let sample = ctx.evaluation.unwrap_or_else(
                || json!({"body":{"id":42,"name":"#1001","total_price":"25.00","currency":"USD"}}),
            );
            let mut headers = webhook::sample_headers(&sample)?;
            for (name, value) in [
                ("x-shopify-topic", "orders/create"),
                ("x-shopify-shop-domain", "example.myshopify.com"),
                ("x-shopify-webhook-id", "preview"),
            ] {
                headers
                    .entry(name)
                    .or_insert(axum::http::HeaderValue::from_static(value));
            }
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
                summary: "Shopify test".into(),
                raw_body: payload["text"].as_str().unwrap().into(),
                payload,
                starts_cooldown: false,
            })
        })
    }
}
