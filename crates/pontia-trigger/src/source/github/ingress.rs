use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use webhook::{
    Auth, header,
    ingress::{PushStatus, ack, record_push},
};

fn update_repos(
    event: &str,
    j: &Value,
    mut repos: Vec<String>,
    mut count: i64,
) -> (Vec<String>, i64) {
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
                repos = names("repositories").map(str::to_owned).collect();
                count = repos.len() as i64;
            }
            Some("deleted") => {
                repos.clear();
                count = 0
            }
            _ => {}
        }
    } else {
        for name in names("repositories_removed") {
            if let Some(i) = repos.iter().position(|r| r.eq_ignore_ascii_case(name)) {
                repos.remove(i);
                count -= 1
            } else if count > repos.len() as i64 {
                count -= 1
            }
        }
        for name in names("repositories_added") {
            if !repos.iter().any(|r| r.eq_ignore_ascii_case(name)) {
                if repos.len() < 200 {
                    repos.push(name.into())
                }
                count += 1;
            }
        }
    }
    repos.truncate(200);
    (repos, count)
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
        let Some((secret_name, Json(repos), count)) =
            sqlx::query_as::<_, (String, Json<Vec<String>>, i64)>(
                "SELECT secret_name,installed_repos,installation_count FROM github_apps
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
        let auth = Auth::GithubHmacSha256 { secret_name };
        if let Err(reason) = auth.verify(Some(&self.github_store()?), h, body, now.as_second()) {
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
        if ["x-github-event", "x-github-delivery"]
            .iter()
            .any(|k| h.get_all(*k).iter().count() > 1)
        {
            return Ok(StatusCode::BAD_REQUEST.into_response());
        }
        let Some(event) = header(h, "x-github-event").map(str::to_ascii_lowercase) else {
            return Ok(StatusCode::BAD_REQUEST.into_response());
        };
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
            let (repos, count) = update_repos(&event, &j, repos, count);
            sqlx::query("UPDATE github_apps SET installed_repos=?,installation_count=?,updated_at=? WHERE hook_id=?").bind(Json(repos)).bind(count).bind(stamp(now)).bind(hook).execute(&self.db).await?;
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
            let Some(delivery) = header(h, "x-github-delivery") else {
                return Ok(StatusCode::BAD_REQUEST.into_response());
            };
            let result = record_push(
                &mut tx,
                &row,
                now,
                Some(format!("gh:{delivery}")),
                format!("GitHub {event}"),
                || render::render(&event, &j, row.action_config.note.as_deref()),
            )
            .await?;
            tx.commit().await?;
            status = status.max(result);
        }
        if status >= PushStatus::Suppressed {
            self.runtime.webhook.notify_one()
        } else {
            sqlx::query("UPDATE github_apps SET ignored_count=ignored_count+1 WHERE hook_id=?")
                .bind(hook)
                .execute(&self.db)
                .await?;
        }
        Ok(ack(status))
    }
}
