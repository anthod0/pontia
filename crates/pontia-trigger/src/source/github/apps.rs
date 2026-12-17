use super::*;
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
    pub async fn rotate_github_route(&self, id: &str) -> Result<String> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let old = self.github_app(id).await?.webhook;
        let hook = Uuid::now_v7();
        let url = self
            .with_new_route(hook, async |url| {
                sqlx::query(
                    "UPDATE github_apps SET hook_id=?1, hook_url=?2, rotated_at=?3, updated_at=?3
                     WHERE app_record_id=?4",
                )
                .bind(hook.to_string())
                .bind(&url)
                .bind(stamp(Timestamp::now()))
                .bind(id)
                .execute(&self.db)
                .await?;
                Ok(url)
            })
            .await?;
        self.remove_route(&old.hook_id).await;
        Ok(url)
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
        let hook: String =
            sqlx::query_scalar("DELETE FROM github_apps WHERE app_record_id=? RETURNING hook_id")
                .bind(id)
                .fetch_one(&mut *tx)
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
        self.remove_route(&hook).await;
        Ok(())
    }
}
