use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::{IntoResponse, Response},
};
use std::time::Duration;

fn ack(status: &str) -> Response {
    let code = if matches!(status, "accepted" | "suppressed") {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    (code, axum::Json(json!({"status":status}))).into_response()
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
        let Some(id) = sqlx::query_scalar::<_, String>(
            "SELECT trigger_id FROM webhook_hooks JOIN triggers USING(trigger_id)
             WHERE hook_id=? AND enabled",
        )
        .bind(hook)
        .fetch_optional(&self.db)
        .await?
        else {
            return Ok(StatusCode::NOT_FOUND.into_response());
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
        let cfg: Config = serde_json::from_value(row.source_config.0.clone())?;
        let now = Timestamp::now();
        let at = stamp(now);
        if let Err(reason) = cfg
            .auth
            .verify(self.secrets.as_deref(), h, &body, now.as_second())
        {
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
        if [
            "x-github-delivery",
            "webhook-id",
            "x-gitlab-event-uuid",
            "x-webhook-delivery",
            "x-github-event",
            "x-webhook-event",
            "x-gitlab-event",
        ]
        .iter()
        .any(|k| h.get_all(*k).iter().count() > 1)
        {
            return Ok(StatusCode::BAD_REQUEST.into_response());
        }
        let ping = cfg.github() && header(h, "x-github-event") == Some("ping");
        let json = if ping {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        let event = cfg.filters.event(cfg.github(), h, &json);
        let ignored = !ping && !cfg.filters.matches(cfg.github(), event, &json);
        let key = cfg.key(h, &body, now.as_second());
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if sqlx::query(
            "UPDATE webhook_hooks SET last_received_at=?1,
             last_ping_at=CASE WHEN ?2 THEN ?1 ELSE last_ping_at END,
             ignored_count=ignored_count+?3 WHERE hook_id=?4 AND EXISTS(
             SELECT 1 FROM triggers WHERE trigger_id=?5 AND enabled AND target_version=?6)",
        )
        .bind(&at)
        .bind(ping)
        .bind(ignored)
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
        if ping || ignored {
            tx.commit().await?;
            return Ok(ack(if ping { "pong" } else { "ignored" }));
        }
        // Suppression aggregates many delivery keys into a single event.
        let fingerprint = key.as_ref().map(|k| hex::encode(Sha256::digest(k)));
        let suppressed = row.source_state["suppressed_keys"].as_array();
        let seen_suppressed = suppressed
            .is_some_and(|keys| keys.iter().any(|v| v.as_str() == fingerprint.as_deref()));
        if let Some(k) = &key
            && (seen_suppressed || sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM trigger_events WHERE trigger_id=? AND dedup_key=?)",
            )
            .bind(&id)
            .bind(k)
            .fetch_one(&mut *tx)
            .await?)
        {
            tx.commit().await?;
            return Ok(ack("duplicate"));
        }
        let cooling = row.cooldown_until.as_ref().filter(|until| *until > &at);
        if cooling.is_some()
            && let Some(hash) = fingerprint
        {
            let mut keys = suppressed.cloned().unwrap_or_default();
            keys.push(Value::String(hash));
            keys.drain(..keys.len().saturating_sub(500));
            sqlx::query(
                "UPDATE triggers SET source_state=json_set(source_state,'$.suppressed_keys',json(?))
                 WHERE trigger_id=?",
            )
            .bind(Json(keys))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        }
        let text = cfg.render(h, &body, &json, event);
        let emitted = EmittedEvent {
            kind: if cooling.is_some() {
                "suppressed"
            } else {
                "fired"
            },
            dedup_key: cooling.map(|t| format!("suppressed:{t}")).or(key),
            summary: format!("Webhook {}", event.chars().take(120).collect::<String>()),
            payload: json!({"text":text,"version":row.target_version}),
            raw_body: text,
            starts_cooldown: cooling.is_none(),
        };
        repository::record(&mut tx, &row, now, &emitted).await?;
        if emitted.starts_cooldown {
            let until = (row.cooldown_sec > 0)
                .then(|| stamp(now + Duration::from_secs(row.cooldown_sec.into())));
            sqlx::query(
                "UPDATE triggers SET last_triggered_at=?,cooldown_until=? WHERE trigger_id=?",
            )
            .bind(at)
            .bind(until)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        if cooling.is_some() {
            return Ok(ack("suppressed"));
        }
        self.runtime.webhook.notify_one();
        Ok(ack("accepted"))
    }
}
