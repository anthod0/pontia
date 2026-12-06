use pontia_core::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AgentClientRow {
    pub client_type: String,
    pub client_key: String,
    pub enabled: bool,
    pub version: Option<String>,
    pub version_checked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone)]
pub struct SqliteAgentClientRepository {
    pool: SqlitePool,
}

impl SqliteAgentClientRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn get(&self, client_type: &str, client_key: &str) -> Result<Option<AgentClientRow>> {
        Ok(
            sqlx::query_as("SELECT client_type, client_key, enabled, version, version_checked_at, created_at, updated_at FROM agent_clients WHERE client_type = ? AND client_key = ?")
                .bind(client_type)
                .bind(client_key)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    pub async fn list(&self) -> Result<Vec<AgentClientRow>> {
        Ok(
            sqlx::query_as("SELECT client_type, client_key, enabled, version, version_checked_at, created_at, updated_at FROM agent_clients ORDER BY client_type, client_key")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub async fn save(&self, client_type: &str, client_key: &str, enabled: bool) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO agent_clients (client_type, client_key, enabled)
            VALUES (?, ?, ?)
            ON CONFLICT (client_type, client_key) DO UPDATE SET
                enabled = excluded.enabled,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(client_type)
        .bind(client_key)
        .bind(enabled)
        .execute(&mut *tx)
        .await?;
        if enabled {
            Self::sync_version(&mut tx, client_type, client_key).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn model_catalog(&self, client: &str, key: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT model_catalog FROM agent_clients
             WHERE client_type = ? AND client_key = ? AND enabled = 1",
        )
        .bind(client)
        .bind(key)
        .fetch_optional(&self.pool)
        .await?
        .flatten())
    }

    pub async fn save_model_catalog(
        &self,
        client: &str,
        key: &str,
        version: Option<&str>,
        catalog: &str,
        fetched_at: i64,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_clients SET model_catalog = ?
             WHERE client_type = ? AND client_key = ? AND enabled = 1 AND version IS ?
             AND (model_catalog IS NULL OR json_extract(model_catalog, '$.fetched_at') <= ?)",
        )
        .bind(catalog)
        .bind(client)
        .bind(key)
        .bind(version)
        .bind(fetched_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn clear_model_catalog(&self, client: &str, key: &str) -> Result<()> {
        sqlx::query(
            "UPDATE agent_clients SET model_catalog = NULL
             WHERE client_type = ? AND client_key = ?",
        )
        .bind(client)
        .bind(key)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn local_version(
        &self,
        client: &str,
        key: &str,
    ) -> Result<(Option<String>, Option<String>)> {
        Ok(sqlx::query_as(
            "SELECT local_version, local_checked_at FROM agent_client_version_cache
             WHERE client_type = ? AND client_key = ?",
        )
        .bind(client)
        .bind(key)
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or_default())
    }

    async fn sync_version(
        tx: &mut sqlx::SqliteTransaction<'_>,
        client: &str,
        key: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_clients AS a SET (version, version_checked_at) = (
            SELECT local_version, local_checked_at FROM agent_client_version_cache AS c
            WHERE c.client_type = a.client_type AND c.client_key = a.client_key)
            WHERE client_type = ? AND client_key = ? AND enabled = 1",
        )
        .bind(client)
        .bind(key)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    pub async fn begin_version_check(
        &self,
        client: &str,
        key: &str,
        started: &str,
        force: bool,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "INSERT INTO agent_client_version_cache(client_type, client_key, local_checked_at)
             VALUES (?, ?, ?) ON CONFLICT(client_type, client_key) DO UPDATE SET
             local_checked_at = excluded.local_checked_at
             WHERE ? OR local_checked_at IS NULL OR julianday(local_checked_at) <= julianday('now', '-15 minutes')",
        )
        .bind(client)
        .bind(key)
        .bind(started)
        .bind(force)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 1 {
            Self::sync_version(&mut tx, client, key).await?;
        }
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn record_version(
        &self,
        client: &str,
        key: &str,
        started: &str,
        version: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "UPDATE agent_client_version_cache SET local_version = ?
             WHERE client_type = ? AND client_key = ? AND local_checked_at = ?",
        )
        .bind(version)
        .bind(client)
        .bind(key)
        .bind(started)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 1 {
            Self::sync_version(&mut tx, client, key).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete(&self, client_type: &str, client_key: &str) -> Result<()> {
        sqlx::query("DELETE FROM agent_clients WHERE client_type = ? AND client_key = ?")
            .bind(client_type)
            .bind(client_key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
