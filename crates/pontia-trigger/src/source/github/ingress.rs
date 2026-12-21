use super::*;
use crate::push::{PushStatus, record_push};
use crate::source::verification::{self, Encoding, header};
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use webhook::ingress::ack;

fn update_repos(event: &str, j: &Value, installations: &mut Installations) {
    let Some(id) = j["installation"]["id"].as_u64() else {
        return;
    };
    let names = |key: &str| {
        j[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["full_name"].as_str())
    };
    if event == "installation" {
        match j["action"].as_str() {
            Some("created") => {
                installations
                    .entry(id)
                    .or_default()
                    .extend(names("repositories").map(str::to_owned));
            }
            Some("deleted") => {
                installations.remove(&id);
            }
            _ => {}
        }
    } else {
        let repos = installations.entry(id).or_default();
        for name in names("repositories_removed") {
            repos.retain(|repo| !repo.eq_ignore_ascii_case(name));
        }
        repos.extend(names("repositories_added").map(str::to_owned));
    }
}

impl TriggerService {
    pub(crate) async fn ingest_github(
        &self,
        app: &str,
        hook: &str,
        h: &HeaderMap,
        body: &[u8],
    ) -> Result<Response> {
        let _app_guard = self.runtime.lock(app).lock_owned().await;
        let Some((secret_name, Json(mut installations))) =
            sqlx::query_as::<_, (String, Json<Installations>)>(
                "SELECT secret_name,installations FROM github_apps
             WHERE app_record_id=? AND hook_id=?",
            )
            .bind(app)
            .bind(hook)
            .fetch_optional(&self.db)
            .await?
        else {
            return Ok(StatusCode::NOT_FOUND.into_response());
        };
        let now = Timestamp::now();
        let verified =
            verification::secret(&self.github_store()?, &secret_name).and_then(|mut key| {
                while matches!(key.last(), Some(b'\r' | b'\n')) {
                    key.pop();
                }
                if key.is_empty() {
                    return Err("empty secret");
                }
                verification::hmac_sha256(
                    &key,
                    h,
                    body,
                    "x-hub-signature-256",
                    "sha256=",
                    &Encoding::Hex,
                )
            });
        if let Err(reason) = verified {
            sqlx::query(
                "UPDATE github_apps SET auth_failure_count=auth_failure_count+1, last_auth_error=?,
             last_auth_error_at=?
             WHERE hook_id=?",
            )
            .bind(reason)
            .bind(stamp(now))
            .bind(hook)
            .execute(&self.db)
            .await?;
            return Ok(StatusCode::UNAUTHORIZED.into_response());
        }
        let (Ok(Some(event)), Ok(delivery)) =
            (header(h, "x-github-event"), header(h, "x-github-delivery"))
        else {
            return Ok(StatusCode::BAD_REQUEST.into_response());
        };
        let event = event.to_ascii_lowercase();
        let ping = event == "ping";
        sqlx::query(
            "UPDATE github_apps SET last_received_at=?1, last_ping_at=CASE WHEN ?2 THEN ?1 ELSE
             last_ping_at END
             WHERE hook_id=?3",
        )
        .bind(stamp(now))
        .bind(ping)
        .bind(hook)
        .execute(&self.db)
        .await?;
        if ping {
            return Ok(ack(PushStatus::Pong));
        }
        let Ok(j) = serde_json::from_slice::<Value>(body) else {
            return Ok(StatusCode::BAD_REQUEST.into_response());
        };
        let lifecycle = matches!(event.as_str(), "installation" | "installation_repositories");
        if lifecycle {
            update_repos(&event, &j, &mut installations);
            sqlx::query("UPDATE github_apps SET installations=?,updated_at=? WHERE hook_id=?")
                .bind(Json(installations))
                .bind(stamp(now))
                .bind(hook)
                .execute(&self.db)
                .await?;
        }
        let ids = sqlx::query_scalar::<_, String>(
            "SELECT trigger_id
             FROM triggers
             WHERE enabled=1
             AND source_kind='github'
             AND json_extract(source_config, '$.app_id')=?",
        )
        .bind(app)
        .fetch_all(&self.db)
        .await?;
        let mut status = PushStatus::Ignored;
        for id in ids {
            let _guard = self.runtime.lock(&id).lock_owned().await;
            let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
            let Some(row) = sqlx::query_as::<_, TriggerRow>(
                "SELECT *
             FROM triggers
             WHERE trigger_id=?
             AND enabled=1
             AND source_kind='github'
             AND json_extract(source_config, '$.app_id')=?",
            )
            .bind(&id)
            .bind(app)
            .fetch_optional(&mut *tx)
            .await?
            else {
                continue;
            };
            let cfg: Config = serde_json::from_value(row.source_config.0.clone())?;
            if !cfg.matches(&event, &j) {
                continue;
            }
            let Some(delivery) = delivery else {
                return Ok(StatusCode::BAD_REQUEST.into_response());
            };
            let result = record_push(
                &mut tx,
                &row,
                now,
                Some(format!("gh:{delivery}")),
                format!("GitHub {event}"),
                || render::render(&event, &j),
            )
            .await?;
            tx.commit().await?;
            if result == PushStatus::Accepted {
                let _ = self.changes.send(row.delivery_target());
            }
            status = status.max(result);
        }
        if status >= PushStatus::Suppressed {
            self.runtime.push.notify_one()
        } else {
            sqlx::query("UPDATE github_apps SET ignored_count=ignored_count+1 WHERE hook_id=?")
                .bind(hook)
                .execute(&self.db)
                .await?;
        }
        Ok(ack(status))
    }
}
