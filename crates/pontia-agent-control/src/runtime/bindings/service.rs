use pontia_core::error::{Error, Result};
use pontia_storage_sqlite::repositories::sessions::SqliteSessionRepository;
use serde_json::Value;
use sqlx::SqlitePool;
use subtle::ConstantTimeEq;
use tokio::sync::Mutex;

use super::{
    RuntimeBindingUpsertRequest,
    request::{is_fork_start, non_empty, validate_required},
};

static RUNTIME_BINDING_UPSERT_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Clone)]
pub struct RuntimeBindingUpsertService {
    pub(super) session_identity_hint: Option<String>,
    pub(super) clients: crate::clients::ClientRegistry,
    pub(super) pontia_home: std::path::PathBuf,
    pub(super) pool: SqlitePool,
    pub(super) events: crate::EventIngestService,
}

impl RuntimeBindingUpsertService {
    pub fn with_session_identity_hint(mut self, session_id: String) -> Self {
        self.session_identity_hint = Some(session_id);
        self
    }

    pub(crate) fn new(
        pontia_home: std::path::PathBuf,
        pool: SqlitePool,
        clients: crate::clients::ClientRegistry,
        events: crate::EventIngestService,
    ) -> Self {
        Self {
            pontia_home,
            pool,
            clients,
            events,
            session_identity_hint: None,
        }
    }

    pub async fn upsert(
        &self,
        request: RuntimeBindingUpsertRequest,
        process: pontia_runtime::ProcessFingerprint,
        session_token: Option<&str>,
    ) -> Result<Value> {
        let _upsert_guard = RUNTIME_BINDING_UPSERT_LOCK.lock().await;
        validate_required("client_type", &request.client_type)?;
        validate_required("client_session_key", &request.client_session_key)?;
        let client_spec = self.clients.spec(&request.client_type).ok_or_else(|| {
            Error::Domain(format!("unsupported client_type: {}", request.client_type))
        })?;
        client_spec.runtime_binding_kind().ok_or_else(|| {
            Error::Domain(format!(
                "runtime binding upsert does not support client_type {}",
                request.client_type
            ))
        })?;
        let launch_cwd = request
            .launch_cwd
            .as_deref()
            .or(request.client_cwd.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| Error::Domain("launch_cwd or client_cwd is required".to_string()))?;
        let existing_session_id = if let Some(session_id) = non_empty(request.session_id.as_deref())
        {
            self.ensure_requested_session(&session_id, &request).await?;
            Some(session_id)
        } else {
            match self
                .session_id_for_client_session(&request.client_type, &request.client_session_key)
                .await?
            {
                Some(session_id) => Some(session_id),
                None => self.unbound_session_id_for_client_session(&request).await?,
            }
        };
        let fork_parent = if is_fork_start(&request) {
            Some(
                self.fork_parent(&request, existing_session_id.as_deref())
                    .await?,
            )
        } else {
            None
        };
        let (launch_directory, workspace) = self
            .events
            .store()
            .resolve_session_directory(launch_cwd)
            .await?;
        if let Some(session_id) = &existing_session_id
            && let Some(session) = crate::ControlQueryService::new(self.pool.clone())
                .get_session(session_id)
                .await?
            && session.workspace_id.is_none()
            && let Some(expected) = session.workspace
            && expected != launch_directory
        {
            return Err(Error::StateConflict(
                "Runtime launch directory differs from its Session".into(),
            ));
        }
        let created_session = existing_session_id.is_none();
        let session_id = match existing_session_id {
            Some(session_id) => {
                let managed_token: Option<String> = sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id=? AND application_id IS NOT NULL")
                    .bind(&session_id).fetch_optional(&self.pool).await?;
                if let Some(expected) = managed_token
                    && !session_token.is_some_and(|token| {
                        bool::from(expected.as_bytes().ct_eq(token.as_bytes()))
                    })
                {
                    return Err(Error::StateConflict(
                        "Registration requires the managed Session credential".into(),
                    ));
                }
                self.ensure_existing_binding_agrees(&session_id, &request)
                    .await?;
                self.ensure_active_runtime_is_not_replaced(&session_id, &request, &process)
                    .await?;
                self.record_resume_lifecycle_for_exited_session(&session_id, &request)
                    .await?;
                session_id
            }
            None if fork_parent.is_some() => {
                if non_empty(request.runtime_id.as_deref()).is_some() {
                    return Err(Error::StateConflict(
                        "registration runtime does not belong to this Session".into(),
                    ));
                }
                self.create_fork_session(
                    &request,
                    workspace.as_ref().ok_or_else(|| {
                        Error::Domain("Forking a Session requires a registered Workspace".into())
                    })?,
                )
                .await?
            }
            None => {
                return Err(Error::NotFound(
                    "No Pontia Session found for this client_session_key".into(),
                ));
            }
        };

        if let Some(parent) = fork_parent {
            self.upsert_fork_lineage(&session_id, &parent, &request)
                .await?;
        }

        let launch_cwd = if let Some(workspace) = workspace {
            SqliteSessionRepository::new(self.pool.clone())
                .update_session_workspace(
                    &session_id,
                    Some(&workspace.canonical_path),
                    Some(&workspace.workspace_id),
                )
                .await?;
            workspace.canonical_path
        } else {
            launch_directory
        };

        self.confirm_binding(
            &session_id,
            &request,
            &launch_cwd,
            client_spec,
            created_session,
            &process,
        )
        .await
    }
}
