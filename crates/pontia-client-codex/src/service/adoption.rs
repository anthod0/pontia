use super::{CodexService, confirmed_exits, observation_changes, string};
use crate::runtime::CodexRuntime;
use pontia_agent_control::{
    PontiaEvent, PontiaEventSource, PontiaEventType, sessions::NativeSessionIdentity,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};

pub(super) enum ThreadOperation<'a> {
    Fork { params: &'a Value },
}

impl CodexService {
    pub(super) async fn adopt_opened_thread(
        &self,
        runtime: &CodexRuntime,
        operation: ThreadOperation<'_>,
        result: &Value,
    ) -> Result<String> {
        let ThreadOperation::Fork { params } = operation;
        let thread = &result["thread"];
        let native = string(thread, "id")?;
        let cwd = string(thread, "cwd")?;
        if thread["canAcceptDirectInput"] != true
            || !matches!(
                thread["status"]["type"].as_str(),
                Some("idle" | "active" | "systemError")
            )
        {
            return Err(Error::Unavailable("Codex thread is not loaded".into()));
        }
        let existing = self
            .store
            .bindings()
            .binding_for_client_session("codex", native)
            .await?;
        let parent = self.fork_parent_session(thread, params).await?;
        for session in existing
            .as_ref()
            .map(|binding| &binding.session_id)
            .into_iter()
            .chain(parent.as_ref())
        {
            if crate::runtime::CodexServerTarget::for_session(&self.store, session).await?
                != runtime.target
            {
                return Err(Error::StateConflict(
                    "Codex thread belongs to another app-server target".into(),
                ));
            }
        }
        let expected_session = existing
            .as_ref()
            .map(|binding| binding.session_id.clone())
            .unwrap_or_else(|| pontia_core::ids::new_session_id().to_string());
        // Fence recovery before publishing a new identity. Existing Sessions retain
        // identity-before-operation lock ordering used by resume commands.
        let mut new_session_guard = if existing.is_none() {
            Some(runtime.lock_session(&expected_session).await)
        } else {
            None
        };
        let session = self
            .event_ingest
            .native_sessions()
            .resolve_subscription_session(
                "codex",
                native,
                NativeSessionIdentity {
                    launch_cwd: cwd.into(),
                    client_session_file: thread["path"].as_str().map(str::to_owned),
                },
                pontia_agent_control::sessions::NativeSubscription {
                    metadata: json!({"codex_control_root":runtime.root,"codex_launch_cwd":cwd}),
                    launch_mode: runtime.target.launch_mode(),
                    ..Default::default()
                },
                Some(&expected_session),
            )
            .await?;
        if session != expected_session {
            new_session_guard = None;
        }
        let _operation_guard = match new_session_guard {
            Some(guard) => guard,
            None => runtime.lock_session(&session).await,
        };
        if self.root(&session).await? != runtime.root
            || crate::runtime::CodexServerTarget::for_session(&self.store, &session).await?
                != runtime.target
        {
            return Err(Error::StateConflict(
                "Codex Session belongs to another control root or app-server target".into(),
            ));
        }
        if let Some(parent) = parent {
            self.record_fork_lineage(&session, &parent, params).await?;
        }
        self.confirm_loaded_thread(runtime, native).await?;
        let state = self
            .queries()
            .session_state(&session)
            .await?
            .ok_or_else(Error::missing_record)?;
        if state == pontia_core::domain::SessionState::Exited {
            self.event_ingest
                .ingest_pontia_event(PontiaEvent::new(
                    &session,
                    None,
                    PontiaEventSource::RuntimeManager,
                    "codex",
                    PontiaEventType::SessionResuming,
                    json!({}),
                ))
                .await?;
        }
        confirmed_exits().lock().await.remove(&session);
        self.clear_reload_suspended(&session).await?;
        self.subscribe_opened_thread(runtime, &session, native)
            .await?;
        Ok(session)
    }

    async fn confirm_loaded_thread(&self, runtime: &CodexRuntime, native: &str) -> Result<()> {
        let connection = runtime.connection().await?;
        let (snapshot, boundary) = connection
            .call_observed(
                "thread/read",
                json!({"threadId":native,"includeTurns":false}),
            )
            .await?;
        if snapshot["thread"]["id"] != native
            || snapshot["thread"]["canAcceptDirectInput"] != true
            || !matches!(
                snapshot["thread"]["status"]["type"].as_str(),
                Some("idle" | "active" | "systemError")
            )
        {
            return Err(Error::Unavailable(
                "Codex thread was unloaded before attachment".into(),
            ));
        }
        {
            let _current = runtime.current_guard().await?;
            let mut unloaded = connection.unloaded_threads.lock().await;
            if unloaded
                .get(native)
                .is_some_and(|sequence| *sequence > boundary)
            {
                return Err(Error::Unavailable(
                    "Codex thread was unloaded before attachment".into(),
                ));
            }
            unloaded.remove(native);
        }
        Ok(())
    }

    async fn subscribe_opened_thread(
        &self,
        runtime: &CodexRuntime,
        session: &str,
        native: &str,
    ) -> Result<()> {
        // Attach without overriding the settings selected for the fork.
        let result = self
            .subscribe_with_params(
                session,
                runtime,
                native,
                false,
                json!({"threadId":native,"excludeTurns":true}),
            )
            .await;
        let _ = observation_changes().send((runtime.root.clone(), runtime.target, session.into()));
        result
    }
}
