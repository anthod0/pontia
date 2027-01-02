use pontia_core::{
    error::{Error, Result},
    ids::{new_message_id, new_session_id},
};
use pontia_runtime::RuntimeStartRequest;
use pontia_storage_sqlite::repositories::{
    inbox::SqliteInboxRepository, sessions::SqliteSessionRepository,
};
use serde_json::json;

use super::{
    CreateSessionRequest, CreatedSession, SessionCommandService, SessionCreationStatus,
    UpdateSessionRequest, validation::validate_handle,
};
use crate::{
    PontiaEvent, PontiaEventSource, PontiaEventType, workspaces::require_active_workspace_id,
};

enum SessionManagementAction {
    Pin,
    Unpin,
    Archive,
    Unarchive,
}

impl SessionCommandService {
    pub async fn create_session(&self, request: CreateSessionRequest) -> Result<CreatedSession> {
        if request.client_type.trim().is_empty() {
            return Err(Error::Domain("client_type must be non-empty".into()));
        }
        let private_directory = if request.mode == pontia_core::SessionMode::Bot {
            if request.ownership.is_none() || request.workspace_id.is_some() {
                return Err(Error::Domain(
                    "Bot mode requires Session ownership and a private launch directory".into(),
                ));
            }
            let directory = request
                .workspace
                .as_deref()
                .ok_or_else(|| Error::Domain("A Session launch directory is required".into()))?;
            let (canonical, _) = self
                .event_ingest
                .store()
                .resolve_session_directory(directory)
                .await?;
            self.event_ingest
                .store()
                .require_managed_launch_directory(std::path::Path::new(&canonical))?;
            Some(canonical)
        } else {
            None
        };
        let _creation_guard = if let Some(ownership) = &request.ownership {
            if ownership.application_id.is_empty() || ownership.reference.is_empty() {
                return Err(Error::Domain(
                    "Session ownership requires an application and reference".into(),
                ));
            }
            let lock = {
                let mut gates = self.creation_gates.lock().unwrap();
                gates.retain(|_, gate| gate.strong_count() > 0);
                let slot = gates.entry(ownership.clone()).or_default();
                slot.upgrade().unwrap_or_else(|| {
                    let gate = std::sync::Arc::new(tokio::sync::Mutex::new(()));
                    *slot = std::sync::Arc::downgrade(&gate);
                    gate
                })
            };
            let guard = lock.lock_owned().await;
            if let Some(session_id) = self.queries.find_session_by_ownership(ownership).await? {
                return Ok(CreatedSession {
                    session: self.command_session(&session_id).await?,
                    initial_turn: None,
                    status: SessionCreationStatus::Existing,
                });
            }
            Some(guard)
        } else {
            None
        };
        self.clients.for_client(&request.client_type)?;
        let client_config = self
            .clients
            .registry()
            .get(&request.client_type)
            .and_then(|entry| entry.configuration.as_ref());
        let client_key = match client_config {
            Some(config) => config.key(&request.metadata)?,
            None => "default".into(),
        };
        if !client_config.map_or(request.mode == Default::default(), |config| {
            config.supports_mode(&client_key, request.mode)
        }) {
            return Err(Error::Unsupported(format!(
                "Client {} cannot start in {:?} mode",
                request.client_type, request.mode
            )));
        }
        if let Some(model) = &request.model {
            if model.trim().is_empty() {
                return Err(Error::Domain("model must be non-empty".into()));
            }
            if !client_config.is_some_and(|config| config.supports_startup_model()) {
                return Err(Error::Unsupported(
                    "Model selection at startup is unavailable for this client".into(),
                ));
            }
        }
        if let Some(effort) = &request.reasoning_effort {
            if effort.trim().is_empty() {
                return Err(Error::Domain("reasoning_effort must be non-empty".into()));
            }
            if !client_config.is_some_and(|config| config.supports_startup_reasoning_effort()) {
                return Err(Error::Unsupported(
                    "Reasoning effort selection at startup is unavailable for this client".into(),
                ));
            }
        }
        let client_settings = crate::agent_clients::AgentClientService::new(
            self.pool.clone(),
            self.clients.registry().clone(),
        );
        client_settings
            .for_creation_key(&request.client_type, &client_key)
            .await?;

        let instructions = crate::SessionInstructionsService::new(self.pool.clone())
            .with_clients(self.clients.registry().clone())
            .resolve(
                &request.client_type,
                request.system_instructions.as_deref(),
                request
                    .include_standalone_session_instructions
                    .then_some(&self.pontia_home),
            )?;

        let handle = request.handle.as_deref();
        if let Some(handle) = handle {
            validate_handle(handle)?;
        }
        if request.workspace.is_some() && request.workspace_id.is_some() {
            return Err(Error::Domain(
                "workspace and workspace_id cannot both be provided".to_string(),
            ));
        }
        if let Some(handle) = handle
            && request.workspace.is_none()
            && request.workspace_id.is_none()
        {
            return Err(Error::Domain(format!(
                "Cannot create session with handle {handle} because workspace is required."
            )));
        }

        let (runtime_directory, workspace_record) = if let Some(directory) = private_directory {
            (directory, None)
        } else if let Some(workspace_id) = request.workspace_id.as_deref() {
            let workspace = require_active_workspace_id(&self.pool, workspace_id).await?;
            if !std::path::Path::new(&workspace.canonical_path).is_dir() {
                return Err(Error::StateConflict(format!(
                    "Workspace directory {} is unavailable",
                    workspace.canonical_path
                )));
            }
            (workspace.canonical_path.clone(), Some(workspace))
        } else if let Some(directory) = request.workspace.as_deref() {
            self.event_ingest
                .store()
                .resolve_session_directory(directory)
                .await?
        } else {
            return Err(Error::Domain(
                "A Session launch directory is required".into(),
            ));
        };
        if let Some(handle) = handle {
            let workspace = workspace_record.as_ref().ok_or_else(|| {
                Error::Domain("Session handles require a registered Workspace".into())
            })?;
            self.ensure_handle_available(&workspace.workspace_id, handle)
                .await?;
        }
        let runtime_workspace = Some(runtime_directory);
        let runtime_workspace_name = workspace_record
            .as_ref()
            .and_then(|record| record.name.clone());

        let session_id = new_session_id().to_string();
        let runtime_id = pontia_core::ids::new_runtime_id().to_string();
        let _launch = pontia_runtime::launch_lock::launch(&self.pontia_home)?;
        let ingest = self.event_ingest.clone();

        let initial_input = request
            .initial_task
            .map(|task| crate::InputPayload::new(task.input).with_metadata(task.metadata));
        if initial_input
            .as_ref()
            .is_some_and(|input| input.text.trim().is_empty())
        {
            return Err(Error::Domain("input must not be blank".into()));
        }
        let actor = self.inbox.scheduler.session(&session_id);
        // Ready events can wake the scheduler while the client is still provisioning.
        let _initial_guard = if initial_input.is_some() {
            Some(actor.lock().await)
        } else {
            None
        };

        ingest
            .ingest_pontia_event(PontiaEvent::new(
                session_id.clone(),
                None,
                PontiaEventSource::ExternalApi,
                request.client_type.clone(),
                PontiaEventType::SessionCreated,
                json!({
                    "workspace": runtime_workspace,
                    "workspace_id": workspace_record.as_ref().map(|record| &record.workspace_id),
                    "title": request.title,
                    "handle": request.handle,
                    "description": request.description,
                    "session_instructions": instructions,
                    "metadata": request.metadata,
                    "ownership": request.ownership,
                    "runtime_environment": request.runtime_environment,
                    "mode": request.mode,
                }),
            ))
            .await?;
        let adapter = self.clients.for_client(&request.client_type)?;
        if !adapter.prepares_on_input() {
            ingest
                .ingest_pontia_event(PontiaEvent::new(
                    session_id.clone(),
                    None,
                    PontiaEventSource::ExternalApi,
                    request.client_type.clone(),
                    PontiaEventType::SessionStarting,
                    json!({"runtime_id": runtime_id}),
                ))
                .await?;
        }

        let environment = self.queries.runtime_environment(&session_id).await?;
        let initial_message_id = match &initial_input {
            Some(input) => {
                let message_id = new_message_id().to_string();
                self.inbox
                    .queue_input_locked(&message_id, &session_id, input)
                    .await?;
                Some(message_id)
            }
            None => None,
        };
        let runtime = adapter
            .start(
                &self.pontia_home,
                RuntimeStartRequest {
                    reasoning_effort: request.reasoning_effort,
                    mode: request.mode,
                    model: request.model,
                    runtime_id: Some(runtime_id.clone()),
                    session_id: session_id.clone(),
                    client_type: request.client_type.clone(),
                    workspace: runtime_workspace.clone(),
                    workspace_name: runtime_workspace_name,
                    handle: request.handle.clone(),
                    start_command: None,
                    environment,
                },
            )
            .await;
        let runtime = match runtime {
            Ok(runtime) => runtime,
            Err(error) => {
                if let Some(message_id) = initial_message_id {
                    SqliteInboxRepository::new(self.pool.clone())
                        .remove(&session_id, &message_id)
                        .await?;
                    self.inbox.queue_changed(&session_id);
                }
                ingest.ingest_pontia_event(PontiaEvent::new(&session_id, None, PontiaEventSource::RuntimeManager, &request.client_type, PontiaEventType::SessionError,
                    json!({"runtime_id": runtime_id, "reason": "startup_failed", "failure": {"message": error.to_string()}}))).await?;
                return Err(error);
            }
        };
        let status = if let Some(runtime) = runtime {
            self.upsert_runtime_binding(
                &session_id,
                &runtime,
                adapter.spec.adapter.control_runtime_role,
            )
            .await?;

            ingest
                .ingest_pontia_event(PontiaEvent::new(
                    session_id.clone(),
                    None,
                    PontiaEventSource::RuntimeManager,
                    request.client_type.clone(),
                    PontiaEventType::SessionStarted,
                    json!({}),
                ))
                .await?;
            ingest
                .ingest_in_process_ready_event(
                    &request.client_type,
                    &session_id,
                    runtime.runtime_id(),
                )
                .await?;
            SessionCreationStatus::Started
        } else {
            SessionCreationStatus::AwaitingRuntime
        };

        let initial_turn = if let Some(input) = initial_input {
            let turn = self
                .turns
                .prepare_initial(&session_id, &input.text, &input.metadata)
                .await?;
            self.inbox.drain_inbox_locked(&session_id, &actor).await?;
            self.inbox.notify_available(&session_id);
            turn
        } else {
            None
        };
        Ok(CreatedSession {
            session: self.command_session(&session_id).await?,
            initial_turn,
            status,
        })
    }

    pub(super) async fn command_session(&self, session_id: &str) -> Result<crate::SessionView> {
        self.queries
            .get_session(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))
    }

    pub async fn pin_session(&self, session_id: &str) -> Result<crate::SessionView> {
        self.update_session_management_state(session_id, SessionManagementAction::Pin)
            .await
    }

    pub async fn unpin_session(&self, session_id: &str) -> Result<crate::SessionView> {
        self.update_session_management_state(session_id, SessionManagementAction::Unpin)
            .await
    }

    pub async fn archive_session(&self, session_id: &str) -> Result<crate::SessionView> {
        self.update_session_management_state(session_id, SessionManagementAction::Archive)
            .await
    }

    pub async fn unarchive_session(&self, session_id: &str) -> Result<crate::SessionView> {
        self.update_session_management_state(session_id, SessionManagementAction::Unarchive)
            .await
    }

    async fn update_session_management_state(
        &self,
        session_id: &str,
        action: SessionManagementAction,
    ) -> Result<crate::SessionView> {
        let repository = SqliteSessionRepository::new(self.pool.clone());
        let rows_affected = match action {
            SessionManagementAction::Pin => repository.pin_session(session_id).await?,
            SessionManagementAction::Unpin => repository.unpin_session(session_id).await?,
            SessionManagementAction::Archive => repository.archive_session(session_id).await?,
            SessionManagementAction::Unarchive => repository.unarchive_session(session_id).await?,
        };
        if rows_affected == 0 {
            return Err(Error::NotFound(format!("session {session_id} not found")));
        }

        if let Some(cache) = &self.event_ingest.cache {
            cache
                .touch(session_id, time::OffsetDateTime::now_utc().unix_timestamp())
                .await;
        }
        if let Some(events) = self.event_ingest.agent_events() {
            events.session_state_changed(session_id, crate::SessionStateScope::Management);
        }
        self.command_session(session_id).await
    }

    pub async fn update_session(
        &self,
        session_id: &str,
        request: UpdateSessionRequest,
    ) -> Result<crate::SessionView> {
        let query = &self.queries;
        let existing = query
            .get_session(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        let title = request
            .title
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);

        self.event_ingest
            .clone()
            .ingest_pontia_event(PontiaEvent::new(
                session_id.to_string(),
                None,
                PontiaEventSource::ExternalApi,
                existing.client_type,
                PontiaEventType::SessionTitleUpdated,
                json!({ "title": title }),
            ))
            .await?;

        self.command_session(session_id).await
    }
}
