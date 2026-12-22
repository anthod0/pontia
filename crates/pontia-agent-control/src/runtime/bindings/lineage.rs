use pontia_core::error::{Error, Result};
use pontia_storage_sqlite::repositories::{
    agent_bindings::SqliteAgentBindingRepository, sessions::SqliteSessionRepository,
};
use serde_json::json;

use super::{
    RuntimeBindingUpsertRequest, request::non_empty, service::RuntimeBindingUpsertService,
};

impl RuntimeBindingUpsertService {
    pub(super) async fn fork_parent(
        &self,
        request: &RuntimeBindingUpsertRequest,
        child_session_id: Option<&str>,
    ) -> Result<String> {
        let parent_session_id = self.resolve_parent_session_id(request).await?.ok_or_else(|| {
            Error::Domain(
                "fork runtime binding upsert requires parent_session_id or parent_client_session_key"
                    .to_string(),
            )
        })?;
        if Some(parent_session_id.as_str()) == child_session_id {
            return Err(Error::Domain(
                "fork child session cannot be the same as parent session".to_string(),
            ));
        }
        let parent = SqliteSessionRepository::new(self.pool.clone())
            .get_session(&parent_session_id)
            .await?
            .ok_or_else(|| {
                Error::NotFound(format!("parent session {parent_session_id} not found"))
            })?;
        if parent.client_type != request.client_type {
            return Err(Error::StateConflict(
                "Fork parent uses a different client".into(),
            ));
        }
        Ok(parent_session_id)
    }

    pub(super) async fn upsert_fork_lineage(
        &self,
        child_session_id: &str,
        parent_session_id: &str,
        request: &RuntimeBindingUpsertRequest,
    ) -> Result<()> {
        let parent_client_session_key =
            match non_empty(request.parent_client_session_key.as_deref()) {
                Some(key) => Some(key),
                None => {
                    SqliteAgentBindingRepository::new(self.pool.clone())
                        .client_session_key_for_session(parent_session_id, &request.client_type)
                        .await?
                }
            };
        let metadata = if request.lineage_metadata.is_null() {
            json!({})
        } else {
            request.lineage_metadata.clone()
        };
        sqlx::query(
            r#"INSERT INTO session_lineage
               (child_session_id, parent_session_id, relation_type, forked_from_turn_id,
                forked_from_client_node_id, parent_client_session_key, child_client_session_key,
                metadata)
               VALUES (?, ?, 'fork', ?, ?, ?, ?, ?)
               ON CONFLICT(child_session_id) DO UPDATE SET
                   parent_session_id = excluded.parent_session_id,
                   relation_type = excluded.relation_type,
                   forked_from_turn_id = excluded.forked_from_turn_id,
                   forked_from_client_node_id = excluded.forked_from_client_node_id,
                   parent_client_session_key = excluded.parent_client_session_key,
                   child_client_session_key = excluded.child_client_session_key,
                   metadata = excluded.metadata"#,
        )
        .bind(child_session_id)
        .bind(parent_session_id)
        .bind(non_empty(request.forked_from_turn_id.as_deref()))
        .bind(non_empty(request.forked_from_client_node_id.as_deref()))
        .bind(parent_client_session_key)
        .bind(non_empty(Some(&request.client_session_key)))
        .bind(serde_json::to_string(&metadata)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn resolve_parent_session_id(
        &self,
        request: &RuntimeBindingUpsertRequest,
    ) -> Result<Option<String>> {
        let parent_id = non_empty(request.parent_session_id.as_deref());
        let Some(key) = non_empty(request.parent_client_session_key.as_deref()) else {
            return Ok(parent_id);
        };
        let bound = self
            .session_id_for_client_session(&request.client_type, &key)
            .await?
            .ok_or_else(|| Error::NotFound("Fork parent client_session_key not found".into()))?;
        if parent_id.is_some_and(|id| id != bound) {
            return Err(Error::StateConflict(
                "Fork parent identities disagree".into(),
            ));
        }
        Ok(Some(bound))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fork_parent_must_exist_and_match_the_client_and_native_key() {
        let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&db).await.unwrap();
        sqlx::query("INSERT INTO sessions (session_id, client_type, state) VALUES ('parent','pi','starting')")
            .execute(&db).await.unwrap();
        let root = tempfile::tempdir().unwrap();
        let state = crate::AgentControl::builder(db, root.path().into()).build();
        let service = state.client_context().session_runtimes();
        let mut request: RuntimeBindingUpsertRequest = serde_json::from_value(json!({
            "client_type":"pi", "client_session_key":"child", "start_kind":"fork",
            "parent_session_id":"parent"
        }))
        .unwrap();
        assert_eq!(service.fork_parent(&request, None).await.unwrap(), "parent");
        assert!(service.fork_parent(&request, Some("parent")).await.is_err());
        request.client_type = "other".into();
        assert!(service.fork_parent(&request, None).await.is_err());
        request.client_type = "pi".into();
        request.parent_client_session_key = Some("unknown".into());
        assert!(service.fork_parent(&request, None).await.is_err());
    }
}
