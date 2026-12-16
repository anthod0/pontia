use super::*;
use std::time::Duration;
use webhook::{FileSecrets, WebhookRoute};

#[derive(Debug)]
pub enum UnlinkError {
    AppInUse { trigger_count: i64 },
    Other(Error),
}
impl From<Error> for UnlinkError {
    fn from(e: Error) -> Self {
        Self::Other(e)
    }
}
impl From<sqlx::Error> for UnlinkError {
    fn from(e: sqlx::Error) -> Self {
        Self::Other(e.into())
    }
}

#[derive(sqlx::FromRow)]
pub struct GithubApp {
    pub app_record_id: String,
    pub github_app_id: i64,
    pub slug: String,
    pub name: String,
    pub owner_login: String,
    pub owner_type: String,
    pub html_url: String,
    installations: Json<Installations>,
    pub subscribed_events: Option<Json<Vec<String>>>,
    pub trigger_count: i64,
    #[sqlx(flatten)]
    pub webhook: WebhookRoute,
}
impl GithubApp {
    pub fn installation_count(&self) -> usize {
        self.installations.len()
    }
    pub fn installed_repos(&self) -> Vec<&str> {
        self.installations
            .values()
            .flatten()
            .map(String::as_str)
            .collect()
    }
    pub fn install_url(&self) -> String {
        format!("https://github.com/apps/{}/installations/new", self.slug)
    }
    pub fn settings_url(&self) -> String {
        let org = if self.owner_type == "Organization" {
            format!("/organizations/{}", self.owner_login)
        } else {
            String::new()
        };
        format!("https://github.com{org}/settings/apps/{}", self.slug)
    }
}
async fn secret_name(db: &mut SqliteConnection, id: &str) -> Result<String> {
    sqlx::query_scalar("SELECT secret_name FROM github_apps WHERE app_record_id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| Error::NotFound(id.into()))
}
impl TriggerService {
    pub(super) fn github_store(&self) -> Result<FileSecrets> {
        self.secrets
            .as_ref()
            .and_then(|s| s.github_store())
            .ok_or_else(|| Error::Unavailable("GitHub secret store unavailable".into()))
    }
    pub async fn github_apps(&self) -> Result<Vec<GithubApp>> {
        self.query_apps(None).await
    }
    pub async fn github_app(&self, id: &str) -> Result<GithubApp> {
        self.query_apps(Some(id))
            .await?
            .pop()
            .ok_or_else(|| Error::NotFound(id.into()))
    }
    async fn query_apps(&self, id: Option<&str>) -> Result<Vec<GithubApp>> {
        Ok(sqlx::query_as(
            "SELECT a.*, (SELECT count(*)
             FROM triggers
             WHERE source_kind='github'
             AND json_extract(source_config, '$.app_id')=a.app_record_id) trigger_count
             FROM github_apps a
             WHERE ?1 IS NULL OR a.app_record_id=?1
             ORDER BY a.created_at",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?)
    }
    pub async fn replace_github_secret(&self, id: &str, value: &[u8]) -> Result<()> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let name = secret_name(&mut *self.db.acquire().await?, id).await?;
        self.github_store()?.replace(&name, value)
    }
    pub async fn renew_github_route(&self, id: &str, rotate: bool) -> Result<String> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let old = self.github_app(id).await?.webhook;
        let hook = if rotate {
            Uuid::now_v7()
        } else {
            Uuid::parse_str(&old.hook_id).map_err(|_| Error::Domain("invalid hook id".into()))?
        };
        let route = self.sign_route(hook).await?;
        sqlx::query(
            "UPDATE github_apps SET hook_id=?1, edge_id=?2, edge_origin=?3, routing_token=?4,
             token_issued_at=?5, token_expires_at=?6, rotated_at=CASE WHEN ?7 THEN ?5 ELSE
             rotated_at END, updated_at=?5, reminded_days=NULL
             WHERE app_record_id=?8",
        )
        .bind(hook.to_string())
        .bind(route.edge_id.to_string())
        .bind(route.edge_origin)
        .bind(route.token)
        .bind(stamp(Timestamp::now()))
        .bind(stamp(parse(&route.expires_at)?))
        .bind(rotate)
        .bind(id)
        .execute(&self.db)
        .await?;
        Ok(route.hook_url)
    }
    pub async fn unlink_github_app(
        &self,
        id: &str,
        force: bool,
    ) -> std::result::Result<(), UnlinkError> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let store = self.github_store()?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let name = secret_name(&mut tx, id).await?;
        let trigger_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM triggers
             WHERE source_kind='github' AND json_extract(source_config,'$.app_id')=?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if trigger_count > 0 && !force {
            return Err(UnlinkError::AppInUse { trigger_count });
        }
        sqlx::query(
            "UPDATE triggers SET enabled=0, disabled_reason='target_unavailable',
             source_state='{}', updated_at=?
             WHERE source_kind='github'
             AND json_extract(source_config, '$.app_id')=?",
        )
        .bind(stamp(Timestamp::now()))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM github_manifest_sessions WHERE completed_app_record_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM github_apps WHERE app_record_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let key = format!("{name}.pem");
        let pem = store.read_secret(&key)?;
        let secret = store.read_secret(&name)?;
        store.remove(&name)?;
        if let Err(e) = store.remove(&key) {
            store.import(&name, &secret)?;
            return Err(e.into());
        }
        if let Err(e) = tx.commit().await {
            store.import(&name, &secret)?;
            store.import(&key, &pem)?;
            return Err(e.into());
        }
        Ok(())
    }
    pub(crate) async fn github_reminders(&self, now: Timestamp) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let apps = sqlx::query_as::<_, (String, String, String, Option<i64>)>(
            "SELECT app_record_id, name, token_expires_at, reminded_days
             FROM github_apps
             WHERE token_expires_at>?
             AND token_expires_at<=?",
        )
        .bind(stamp(now))
        .bind(stamp(now + Duration::from_secs(30 * 86400)))
        .fetch_all(&mut *tx)
        .await?;
        for (id, name, expires, previous) in apps {
            let days = if parse(&expires)?.as_second() - now.as_second() <= 7 * 86400 {
                7
            } else {
                30
            };
            if previous.is_some_and(|d| d <= days) {
                continue;
            }
            let rows = sqlx::query_as::<_, TriggerRow>(
                "SELECT *
             FROM triggers
             WHERE enabled=1
             AND source_kind='github'
             AND json_extract(source_config, '$.app_id')=?
             AND target_application_id IN ('bot', 'bot_topic')
             ORDER BY target_application_id, trigger_id",
            )
            .bind(&id)
            .fetch_all(&mut *tx)
            .await?;
            let mut bots = std::collections::HashSet::new();
            for row in &rows {
                if !bots.insert(row.target_id.split(':').next()) {
                    continue;
                }
                let text = format!(
                    "GitHub App {name} webhook URL expires on {expires}. Renew it in Dashboard and update GitHub."
                );
                repository::record(
                    &mut tx,
                    row,
                    now,
                    &EmittedEvent {
                        kind: "fired",
                        dedup_key: Some(format!("expiry:{id}:{expires}:{days}")),
                        summary: "GitHub webhook URL expiring".into(),
                        payload: json!({"text":text,"version":row.target_version}),
                        raw_body: text,
                        starts_cooldown: false,
                    },
                )
                .await?;
            }
            if !rows.is_empty() {
                sqlx::query("UPDATE github_apps SET reminded_days=? WHERE app_record_id=?")
                    .bind(days)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }
}
