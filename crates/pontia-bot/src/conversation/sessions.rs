use std::collections::BTreeMap;

use pontia_agent_control::{
    CreateSessionRequest, LaunchableAgentProfile, SessionOwnership, queries::SessionSnapshot,
};
use pontia_core::{Error, Result, SessionMode};

use super::{APPLICATION_ID, Activity, ConversationService, ConversationUpdate};
use crate::{identity::BotRole, records::Bot};

impl ConversationService {
    pub fn supports_bot_client(&self, client_type: &str, client_key: &str) -> bool {
        self.control
            .clients()
            .get(client_type)
            .is_some_and(|entry| {
                entry.spec.capabilities.steer
                    && entry.instructions.is_some()
                    && entry.configuration.as_ref().is_some_and(|config| {
                        config.supports_startup_model()
                            && config.supports_mode(client_key, SessionMode::Bot)
                    })
            })
    }

    fn require_task_client(&self, client_type: &str) -> Result<()> {
        if !self
            .control
            .clients()
            .get(client_type)
            .is_some_and(|entry| {
                entry.spec.capabilities.accept_task && entry.instructions.is_some()
            })
        {
            return Err(Error::Unsupported(
                "Client cannot run tasks with injected instructions".into(),
            ));
        }
        Ok(())
    }

    /// Profiles that can currently start a helper; unavailable ones are left out of the list.
    pub(super) async fn helper_profiles(&self) -> Result<Vec<LaunchableAgentProfile>> {
        let mut launchable = Vec::new();
        for profile in self.control.agent_profiles().list_launchable().await? {
            if self.require_helper_client(&profile.client_type).is_err() {
                continue;
            }
            if profile.builtin
                && self
                    .control
                    .agent_profiles()
                    .launch_client_unavailable_reason(
                        &profile.client_type,
                        &profile.client_key,
                        true,
                    )
                    .await?
                    .is_some()
            {
                continue;
            }
            launchable.push(profile);
        }
        Ok(launchable)
    }

    /// Checks the client capabilities a helper Session needs, without launching anything.
    pub(crate) fn require_helper_client(&self, client_type: &str) -> Result<()> {
        self.require_task_client(client_type)?;
        if !self
            .control
            .clients()
            .spec(client_type)
            .is_some_and(|spec| spec.capabilities.steer)
        {
            return Err(Error::Unsupported(
                "Client cannot run a helper Session".into(),
            ));
        }
        Ok(())
    }

    pub(crate) async fn task_session_request(
        &self,
        client_type: &str,
        client_key: &str,
        model: Option<&str>,
        ownership: SessionOwnership,
        instructions: &str,
        mode: pontia_core::SessionMode,
    ) -> Result<CreateSessionRequest> {
        self.require_task_client(client_type)?;
        if mode == pontia_core::SessionMode::Memory
            && !self
                .control
                .clients()
                .get(client_type)
                .and_then(|entry| entry.configuration.as_ref())
                .is_some_and(|config| config.supports_mode(client_key, mode))
        {
            return Err(Error::Unsupported(
                "Client cannot start Memory Sessions".into(),
            ));
        }
        let metadata = self.session_metadata(client_type, client_key).await?;
        Ok(CreateSessionRequest {
            reasoning_effort: None,
            launch_mode: Default::default(),
            mode,
            model: model.map(Into::into),
            client_type: client_type.into(),
            title: None,
            description: None,
            workspace: None,
            workspace_id: None,
            handle: None,
            system_instructions: Some(instructions.into()),
            include_standalone_session_instructions: false,
            metadata,
            initial_task: None,
            runtime_environment: self.tool_environment(),
            ownership: Some(ownership),
        })
    }

    async fn session_metadata(
        &self,
        client_type: &str,
        client_key: &str,
    ) -> Result<serde_json::Value> {
        self.control
            .clients()
            .creation_metadata(&self.control.db(), client_type, client_key)
            .await
    }

    fn tool_environment(&self) -> BTreeMap<String, String> {
        [(
            crate::identity::TOOL_ADDR_ENV.into(),
            self.tool_addr.to_string(),
        )]
        .into()
    }

    pub(super) async fn current_session(&self, bot: Bot, activity: &Activity) -> Result<String> {
        if let Some(session_id) = &bot.current_session_id {
            let snapshot = self
                .control
                .queries()
                .session_snapshot(session_id)
                .await?
                .ok_or_else(|| Error::NotFound(format!("Session {session_id} not found")))?;
            if !matches!(snapshot.state.as_str(), "exited" | "error") {
                return Ok(session_id.clone());
            }
            if snapshot.state == "error"
                && snapshot.has_agent_binding
                && self.recover_bound_session(&snapshot).await?
            {
                activity.generation_failure.lock().unwrap().take();
                return Ok(session_id.clone());
            }
        }
        let session = self.start_session(&bot, activity).await?;
        self.records
            .set_current_session(&bot.bot_id, Some(&session))
            .await?;
        activity.generation_failure.lock().unwrap().take();
        activity.notify(ConversationUpdate::Reset);
        Ok(session)
    }

    // Called under the delivery lock. Only a confirmed exit permits handoff.
    async fn recover_bound_session(&self, snapshot: &SessionSnapshot) -> Result<bool> {
        let stopped = |s: &SessionSnapshot| {
            s.state == "error"
                && !s.runtimes.is_empty()
                && s.runtimes.iter().all(|runtime| runtime.state == "exited")
        };
        if !stopped(snapshot) {
            return Err(Error::Unavailable("Bot Session exit is unconfirmed".into()));
        }
        let session = &snapshot.session_id;
        let queries = self.control.queries();
        let commands = self.control.session_commands();
        if snapshot.client_type == "acp" {
            // Runtime exit precedes ACP's automatic native load. Wait for its outcome.
            let error = queries
                .latest_event(session, pontia_core::domain::EventType::SessionError)
                .await?;
            if !error.is_some_and(|data| {
                data["reason"] == "acp_recovery_failed"
                    && data["runtime_id"] == snapshot.runtimes[0].runtime_id
            }) {
                return Err(Error::Unavailable("Bot Session recovery is pending".into()));
            }
        } else {
            match commands.resume_for_input(session).await {
                Ok(()) => return Ok(true),
                Err(error @ Error::ControlUnknown(_)) => return Err(error),
                Err(error) => {
                    if !queries
                        .session_snapshot(session)
                        .await?
                        .as_ref()
                        .is_some_and(stopped)
                    {
                        return Err(error);
                    }
                }
            }
        }
        if commands.terminate_session(session).await?.state != "exited" {
            return Err(Error::Unavailable("Bot Session exit is unconfirmed".into()));
        }
        Ok(false)
    }

    pub(super) async fn start_session(&self, bot: &Bot, activity: &Activity) -> Result<String> {
        if !self.supports_bot_client(&bot.client_type, &bot.client_key) {
            return Err(Error::Unsupported("Client cannot run a Bot Session".into()));
        }
        self.records.initialize(&bot.bot_id).await?;
        let directory = self.records.directory(&bot.bot_id).await?;
        let default_workspace =
            crate::workspaces::initialize_default(&self.control.db(), self.default_workspace()?)
                .await?;
        let (handoff, included) = {
            let _recording = activity.recording.lock().await;
            let pending: Vec<_> = activity
                .pending_inputs
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .collect();
            self.handoff
                .generate_for_input(
                    &bot.bot_id,
                    &crate::helpers::contexts(&self.control, &bot.bot_id, None).await?,
                    &self.helper_profiles().await?,
                    &pending,
                    &default_workspace.workspace_id,
                )
                .await
                .map_err(|error| Error::Domain(format!("Cannot prepare Bot handoff: {error}")))?
        };
        let session_id = self
            .create_chat_session(
                bot,
                &directory,
                handoff,
                BotRole::Bot.new_session_reference(&bot.bot_id),
            )
            .await?;
        self.control
            .session_commands()
            .await_ready(&session_id)
            .await?;
        *activity.handoff_messages.lock().unwrap() = Some((session_id.clone(), included));
        Ok(session_id)
    }

    pub(super) async fn create_chat_session(
        &self,
        bot: &Bot,
        directory: &std::path::Path,
        instructions: String,
        reference: String,
    ) -> Result<String> {
        let mut environment = self.tool_environment();
        if let Some(topic) = crate::session_reference::BotSessionRef::parse(&reference)
            .and_then(|binding| binding.topic_id)
        {
            environment.insert(crate::identity::TOPIC_ID_ENV.into(), topic.into());
        }
        environment.insert(crate::identity::BOT_ID_ENV.into(), bot.bot_id.clone());
        let outcome = self
            .control
            .session_commands()
            .create_session(CreateSessionRequest {
                reasoning_effort: bot.reasoning_effort.clone(),
                launch_mode: pontia_core::LaunchMode::Background,
                mode: SessionMode::Bot,
                model: Some(bot.model.clone()),
                client_type: bot.client_type.clone(),
                title: Some(bot.name.clone()),
                description: bot.description.clone(),
                workspace: Some(directory.to_string_lossy().into_owned()),
                workspace_id: None,
                handle: None,
                system_instructions: Some(format!(
                    "{instructions}\n\n{}",
                    pontia_agent_control::device_secrets_instruction(self.control.pontia_home())
                )),
                include_standalone_session_instructions: false,
                metadata: self
                    .session_metadata(&bot.client_type, &bot.client_key)
                    .await?,
                initial_task: None,
                runtime_environment: environment,
                ownership: Some(SessionOwnership {
                    application_id: APPLICATION_ID.into(),
                    reference,
                }),
            })
            .await?;
        Ok(outcome.session.session_id.as_str().to_owned())
    }
}
