use super::*;
use crate::push::{PushStatus, record_push};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::{IntoResponse, Response},
};

pub(crate) fn ack(status: PushStatus) -> Response {
    let code = if status >= PushStatus::Suppressed {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    (code, axum::Json(json!({"status":status}))).into_response()
}

enum HookConfig {
    Generic(Config),
    Linear(linear::Config),
    Sentry(sentry::Config),
    Shopify(shopify::Config),
    Paddle(paddle::Config),
    Stripe(stripe::Config),
}

impl TriggerService {
    pub async fn handle_webhook(&self, hook: Uuid, request: Request<Body>) -> Response {
        match self.ingest(&hook.to_string(), request).await {
            Ok(response) => response,
            Err(e) => {
                tracing::error!(%e,"webhook ingestion failed");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    async fn ingest(&self, hook: &str, request: Request<Body>) -> Result<Response> {
        let id = sqlx::query_scalar::<_, String>(
            "SELECT trigger_id FROM webhook_hooks JOIN triggers USING(trigger_id)
             WHERE hook_id=? AND enabled",
        )
        .bind(hook)
        .fetch_optional(&self.db)
        .await?;
        let app = if id.is_none() {
            let Some(app) = sqlx::query_scalar::<_, String>(
                "SELECT app_record_id FROM github_apps WHERE hook_id=?",
            )
            .bind(hook)
            .fetch_optional(&self.db)
            .await?
            else {
                return Ok(StatusCode::NOT_FOUND.into_response());
            };
            Some(app)
        } else {
            None
        };
        let (parts, stream) = request.into_parts();
        let h = &parts.headers;
        if h.get_all("content-encoding")
            .iter()
            .any(|v| !v.is_empty() && !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Ok(StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response());
        }
        let Ok(body) = to_bytes(stream, 2 * 1024 * 1024).await else {
            return Ok(StatusCode::PAYLOAD_TOO_LARGE.into_response());
        };
        if let Some(app) = app {
            return self.ingest_github(&app, hook, h, &body).await;
        }
        let id = id.unwrap();
        let _guard = self.runtime.lock(&id).lock_owned().await;
        let Some(row) = sqlx::query_as::<_, TriggerRow>(
            "SELECT triggers.* FROM triggers JOIN webhook_hooks USING(trigger_id)
             WHERE hook_id=? AND enabled",
        )
        .bind(hook)
        .fetch_optional(&self.db)
        .await?
        else {
            return Ok(StatusCode::NOT_FOUND.into_response());
        };
        let config = match row.source_kind.as_str() {
            "webhook" => HookConfig::Generic(serde_json::from_value(row.source_config.0.clone())?),
            "linear" => HookConfig::Linear(serde_json::from_value(row.source_config.0.clone())?),
            "sentry" => HookConfig::Sentry(serde_json::from_value(row.source_config.0.clone())?),
            "shopify" => HookConfig::Shopify(serde_json::from_value(row.source_config.0.clone())?),
            "paddle" => HookConfig::Paddle(serde_json::from_value(row.source_config.0.clone())?),
            "stripe" => HookConfig::Stripe(serde_json::from_value(row.source_config.0.clone())?),
            _ => return Ok(StatusCode::NOT_FOUND.into_response()),
        };
        let now = Timestamp::now();
        let at = stamp(now);
        let store = self.secrets.as_deref();
        let verified = match &config {
            HookConfig::Generic(cfg) => cfg.auth.verify(store, h, &body, now.as_second()),
            HookConfig::Linear(cfg) => cfg.verify(store, h, &body),
            HookConfig::Sentry(cfg) => cfg.verify(store, h, &body),
            HookConfig::Shopify(cfg) => cfg.verify(store, h, &body),
            HookConfig::Paddle(cfg) => cfg.verify(store, h, &body, now.as_second()),
            HookConfig::Stripe(cfg) => cfg.verify(store, h, &body, now.as_second()),
        };
        let verified = verified.and_then(|()| {
            let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
            if matches!(config, HookConfig::Linear(_)) && !linear::fresh(&json, now) {
                return Err("invalid Linear timestamp");
            }
            Ok(json)
        });
        let json = match verified {
            Ok(json) => json,
            Err(reason) => {
                sqlx::query(
                    "UPDATE webhook_hooks SET auth_failure_count=auth_failure_count+1,
                 last_auth_error=?,last_auth_error_at=? WHERE hook_id=?
                 AND trigger_id IN (SELECT trigger_id FROM triggers WHERE enabled)",
                )
                .bind(reason)
                .bind(at)
                .bind(hook)
                .execute(&self.db)
                .await?;
                return Ok((
                    StatusCode::UNAUTHORIZED,
                    axum::Json(json!({"error":"unauthorized"})),
                )
                    .into_response());
            }
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if sqlx::query(
            "UPDATE webhook_hooks SET last_received_at=? WHERE hook_id=? AND EXISTS(
             SELECT 1 FROM triggers WHERE trigger_id=? AND enabled AND target_version=?)",
        )
        .bind(&at)
        .bind(hook)
        .bind(&id)
        .bind(row.target_version)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 0
        {
            return Ok(StatusCode::NOT_FOUND.into_response());
        }
        let status = match config {
            HookConfig::Generic(cfg) => {
                let Ok(metadata) = cfg.metadata(h) else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(
                    &mut tx,
                    &row,
                    now,
                    cfg.key(&metadata, &body, now.as_second()),
                    format!("Webhook {:.120}", metadata.event),
                    || cfg.render(&metadata, &body, &json),
                )
                .await?
            }
            HookConfig::Stripe(_) => {
                let Ok(event) = stripe::Event::parse(json) else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(
                    &mut tx,
                    &row,
                    now,
                    Some(event.key()),
                    event.summary(),
                    || event.render(),
                )
                .await?
            }
            HookConfig::Sentry(_) => {
                let Ok(event) = sentry::Event::parse(h, &json) else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(
                    &mut tx,
                    &row,
                    now,
                    Some(event.key(&body)),
                    event.summary(),
                    || event.render(),
                )
                .await?
            }
            HookConfig::Shopify(_) => {
                let Ok(event) = shopify::Event::parse(h, &json) else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(
                    &mut tx,
                    &row,
                    now,
                    Some(format!("shopify:delivery:{}", event.delivery)),
                    event.summary(),
                    || event.render(),
                )
                .await?
            }
            HookConfig::Linear(_) => {
                let (Some(event), Ok(key)) = (linear::Event::parse(&json), linear::key(h, &body))
                else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(&mut tx, &row, now, Some(key), event.summary(), || {
                    event.render()
                })
                .await?
            }
            HookConfig::Paddle(_) => {
                let Ok(event) = paddle::Event::parse(json) else {
                    return Ok(StatusCode::BAD_REQUEST.into_response());
                };
                record_push(
                    &mut tx,
                    &row,
                    now,
                    Some(event.key(&body)),
                    format!("Paddle {:.120}", event.event_type),
                    || event.render(),
                )
                .await?
            }
        };
        tx.commit().await?;
        if status == PushStatus::Accepted {
            let _ = self.changes.send(row.delivery_target());
            self.runtime.push.notify_one();
        }
        Ok(ack(status))
    }
}
