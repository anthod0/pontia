use super::*;
use sqlx::SqliteConnection;

pub struct ActiveEdge {
    pub id: Option<Uuid>,
    pub origin: String,
}

#[derive(sqlx::FromRow)]
pub struct WebhookRoute {
    pub hook_id: String,
    pub edge_id: String,
    pub edge_origin: String,
    pub routing_token: String,
    pub token_issued_at: String,
    pub token_expires_at: String,
    pub rotated_at: Option<String>,
    pub last_received_at: Option<String>,
    pub last_ping_at: Option<String>,
    pub last_auth_error: Option<String>,
    pub last_auth_error_at: Option<String>,
    pub auth_failure_count: i64,
}
impl WebhookRoute {
    pub fn status(&self, now: Timestamp, active_edge: Option<&ActiveEdge>) -> Result<&'static str> {
        let expiry = parse(&self.token_expires_at)?;
        Ok(if now >= expiry {
            "expired"
        } else if active_edge.is_some_and(|edge| {
            edge.origin != self.edge_origin
                || edge.id.is_some_and(|id| id.to_string() != self.edge_id)
        }) {
            "edge_changed"
        } else if expiry.as_millisecond() - now.as_millisecond() <= 30 * 86400000 {
            "expiring_soon"
        } else {
            "active"
        })
    }
    pub(crate) async fn insert(
        db: &mut SqliteConnection,
        id: &str,
        hook: Uuid,
        route: SignedWebhookRoute,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO webhook_hooks(trigger_id,hook_id,edge_id,edge_origin,routing_token,
             token_issued_at,token_expires_at) VALUES(?,?,?,?,?,?,?)",
        )
        .bind(id)
        .bind(hook.to_string())
        .bind(route.edge_id.to_string())
        .bind(route.edge_origin)
        .bind(route.token)
        .bind(stamp(Timestamp::now()))
        .bind(stamp(parse(&route.expires_at)?))
        .execute(db)
        .await?;
        Ok(())
    }
}
impl TriggerService {
    pub fn remote_ready(&self) -> bool {
        self.signer
            .as_ref()
            .is_some_and(|signer| signer.remote_ready())
    }

    pub fn edge_online(&self) -> bool {
        self.active_edge
            .as_ref()
            .is_some_and(|edge| edge.borrow().is_some())
    }

    pub(crate) async fn sign_route(&self, hook: Uuid) -> Result<SignedWebhookRoute> {
        self.signer
            .as_ref()
            .ok_or_else(|| Error::Conflict {
                code: "remote_access_required",
                message: "register this device for remote access".into(),
            })?
            .sign_webhook_token(hook, 31536000)
            .await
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
    pub fn token_status(&self, route: &WebhookRoute) -> Result<&'static str> {
        let edge = self.active_edge.as_ref().map(|rx| rx.borrow());
        route.status(Timestamp::now(), edge.as_deref().and_then(Option::as_ref))
    }
    pub async fn renew_webhook(&self, id: &str) -> Result<()> {
        self.replace_route(id, false).await
    }
    pub async fn rotate_webhook(&self, id: &str) -> Result<()> {
        self.replace_route(id, true).await
    }
    async fn replace_route(&self, id: &str, rotate: bool) -> Result<()> {
        let old = self.webhook_route(id).await?;
        let hook = if rotate {
            Uuid::now_v7()
        } else {
            Uuid::parse_str(&old.hook_id).map_err(|_| Error::Domain("invalid hook id".into()))?
        };
        let route = self.sign_route(hook).await?;
        let _guard = self.runtime.lock(id).lock_owned().await;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        self.check_target(&repository::get::<Value>(&mut tx, id).await?)?;
        if sqlx::query(
            "UPDATE webhook_hooks SET hook_id=?,edge_id=?,edge_origin=?,routing_token=?,
             token_issued_at=?5,token_expires_at=?6,
             rotated_at=CASE WHEN ?7 THEN ?5 ELSE rotated_at END
             WHERE trigger_id=?8 AND hook_id=?9",
        )
        .bind(hook.to_string())
        .bind(route.edge_id.to_string())
        .bind(route.edge_origin)
        .bind(route.token)
        .bind(stamp(Timestamp::now()))
        .bind(stamp(parse(&route.expires_at)?))
        .bind(rotate)
        .bind(id)
        .bind(old.hook_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 0
        {
            return Err(Error::StateConflict("route changed".into()));
        }
        sqlx::query("UPDATE triggers SET source_state=json_remove(source_state,'$.reminded_days') WHERE trigger_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
