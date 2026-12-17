use super::*;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
pub struct WebhookRoute {
    pub hook_id: String,
    pub hook_url: String,
    pub rotated_at: Option<String>,
    pub last_received_at: Option<String>,
    pub last_ping_at: Option<String>,
    pub last_auth_error: Option<String>,
    pub last_auth_error_at: Option<String>,
    pub auth_failure_count: i64,
}
impl WebhookRoute {
    pub(crate) async fn insert(
        db: &mut SqliteConnection,
        id: &str,
        hook: Uuid,
        hook_url: String,
    ) -> Result<()> {
        sqlx::query("INSERT INTO webhook_hooks(trigger_id,hook_id,hook_url) VALUES(?,?,?)")
            .bind(id)
            .bind(hook.to_string())
            .bind(hook_url)
            .execute(db)
            .await?;
        Ok(())
    }
}
impl TriggerService {
    pub fn remote_ready(&self) -> bool {
        self.routes
            .as_ref()
            .is_some_and(|routes| routes.remote_ready())
    }

    pub fn edge_online(&self) -> bool {
        self.edge_online.as_ref().is_some_and(|edge| *edge.borrow())
    }

    pub(crate) async fn with_new_route<T>(
        &self,
        hook: Uuid,
        save: impl AsyncFnOnce(String) -> Result<T>,
    ) -> Result<T> {
        let url = self
            .routes
            .as_ref()
            .ok_or_else(|| Error::Conflict {
                code: "remote_access_required",
                message: "register this device for remote access".into(),
            })?
            .create_route(hook)
            .await?;
        let result = save(url).await;
        if result.is_err() {
            self.remove_route(&hook.to_string()).await;
        }
        result
    }
    pub async fn webhook_route(&self, id: &str) -> Result<WebhookRoute> {
        let route = sqlx::query_as("SELECT * FROM webhook_hooks WHERE trigger_id=?")
            .bind(id)
            .fetch_optional(&self.db)
            .await?
            .ok_or_else(|| Error::NotFound(id.into()))?;
        self.get(id).await?;
        Ok(route)
    }
    // Local removal invalidates delivery even if Cloud is unreachable.
    pub(crate) async fn remove_route(&self, hook: &str) {
        if let Some(routes) = &self.routes
            && let Ok(id) = Uuid::parse_str(hook)
            && let Err(error) = routes.delete_route(id).await
        {
            tracing::warn!(%error, "failed to delete Cloud webhook route");
        }
    }

    pub async fn rotate_webhook(&self, id: &str) -> Result<()> {
        let _guard = self.runtime.lock(id).lock_owned().await;
        let old = self.webhook_route(id).await?;
        let hook = Uuid::now_v7();
        self.with_new_route(hook, async |url| {
            let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
            self.check_target(&repository::get::<Value>(&mut tx, id).await?)?;
            sqlx::query(
                "UPDATE webhook_hooks SET hook_id=?,hook_url=?,rotated_at=? WHERE trigger_id=?",
            )
            .bind(hook.to_string())
            .bind(url)
            .bind(stamp(Timestamp::now()))
            .bind(id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(())
        })
        .await?;
        self.remove_route(&old.hook_id).await;
        Ok(())
    }
}
