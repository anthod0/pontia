use super::ScheduleService;
use crate::{
    APPLICATION_ID, RunReference, ScheduleRow, ScheduleRunRow, ScheduleRunView, scheduler::minute,
};
use jiff::Timestamp;
use pontia_agent_control::{
    CreateSessionRequest, InitialTaskRequest, SessionCreationStatus, SessionOwnership,
};
use pontia_core::{Error, Result, SessionMode};
use std::collections::BTreeMap;

pub(crate) enum TriggerOrigin {
    Manual { force: bool },
    Cron { updated_at: String },
}

impl ScheduleService {
    pub async fn trigger_now(&self, id: &str, force: bool) -> Result<ScheduleRunRow> {
        self.trigger_slot(
            id,
            minute(Timestamp::now()),
            TriggerOrigin::Manual { force },
        )
        .await?
        .ok_or_else(|| Error::NotFound(format!("schedule {id}")))
    }

    pub(crate) async fn trigger_slot(
        &self,
        id: &str,
        slot: Timestamp,
        origin: TriggerOrigin,
    ) -> Result<Option<ScheduleRunRow>> {
        let _lock = self.runtime.lock(id).await;
        let schedule = match self.repository.get(id).await {
            Err(Error::NotFound(_)) if matches!(origin, TriggerOrigin::Cron { .. }) => {
                return Ok(None);
            }
            row => row?,
        };
        if schedule.delivery_target_kind == crate::DeliveryTargetKind::Bot
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE bot_id=? AND archived_at IS NOT NULL)",
            )
            .bind(&schedule.delivery_target_id)
            .fetch_one(&self.control.db())
            .await?
        {
            return match origin {
                TriggerOrigin::Manual { .. } => Err(Error::Conflict {
                    code: "bot_archived",
                    message: "Schedule target is archived".into(),
                }),
                TriggerOrigin::Cron { .. } => Ok(None),
            };
        }
        if let Some(topic) = &schedule.delivery_topic_id {
            let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM bot_topics WHERE bot_id=? AND id=? AND status='open')")
                .bind(&schedule.delivery_target_id).bind(topic).fetch_one(&self.control.db()).await?;
            if !open {
                self.disable(id).await?;
                return match origin {
                    TriggerOrigin::Manual { .. } => Err(crate::repository::topic_unavailable()),
                    TriggerOrigin::Cron { .. } => Ok(None),
                };
            }
        }
        let force = matches!(origin, TriggerOrigin::Manual { force: true });
        if let TriggerOrigin::Cron { updated_at } = origin
            && (!schedule.enabled || schedule.updated_at != updated_at)
        {
            return Ok(None);
        }
        let reference = RunReference::new(id, slot)?;
        if let Some(run) = self.repository.run(&reference).await?
            && !(force && run.skip_reason.is_some())
        {
            return Ok(Some(run));
        }
        if schedule.kind == crate::ScheduleKind::Workflow {
            return self
                .trigger_workflow(schedule, &reference, force)
                .await
                .map(Some);
        }
        if !force && self.session_overlap(&schedule).await? {
            return self
                .repository
                .record_outcome(&reference, crate::repository::RunOutcome::Overlap)
                .await
                .map(Some);
        }
        let request = self.execution_request(schedule, &reference).await?;
        let commands = self.control.session_commands();
        let created = commands.create_session(request).await?;
        let session = &created.session.session_id;
        let run = self.repository.record_run(&reference, session).await?;
        if created.status != SessionCreationStatus::Existing
            || self
                .control
                .queries()
                .session_snapshot(session)
                .await?
                .is_some_and(|snapshot| !snapshot.turns.is_empty() || snapshot.has_unsettled_input)
        {
            commands.exit_when_done(session).await?;
        }
        Ok(Some(run))
    }

    async fn session_overlap(&self, schedule: &ScheduleRow) -> Result<bool> {
        use crate::OverlapPolicy;
        if schedule.overlap_policy == OverlapPolicy::Allow {
            return Ok(false);
        }
        let queries = self.control.queries();
        for id in self.repository.session_runs(&schedule.schedule_id).await? {
            if queries
                .session_state(&id)
                .await?
                .is_some_and(|state| !state.is_terminal())
            {
                if schedule.overlap_policy == OverlapPolicy::Skip {
                    return Ok(true);
                }
                self.control
                    .session_commands()
                    .with_origin(pontia_agent_control::CommandOrigin::application(
                        APPLICATION_ID,
                    ))
                    .terminate_session(&id)
                    .await?;
            }
        }
        Ok(false)
    }

    async fn execution_request(
        &self,
        schedule: ScheduleRow,
        reference: &RunReference,
    ) -> Result<CreateSessionRequest> {
        let profile_id = schedule.profile_id.expect("session schedule has a profile");
        let profile = self
            .control
            .agent_profiles()
            .resolve_launch(&profile_id)
            .await?;
        let (Some(client_type), Some(key)) = (profile.client_type, profile.client_key) else {
            return Err(Error::Domain(format!(
                "Agent Profile {profile_id} must specify a Client"
            )));
        };
        let metadata = self
            .control
            .clients()
            .creation_metadata(&self.control.db(), &client_type, &key)
            .await?;
        Ok(CreateSessionRequest {
            mode: SessionMode::Yolo,
            client_type,
            model: profile.model,
            reasoning_effort: profile.reasoning_effort,
            title: Some(format!("Schedule {}", schedule.schedule_id)),
            workspace: None,
            workspace_id: Some(schedule.workspace_id),
            handle: None,
            description: None,
            system_instructions: profile.system_prompt,
            include_standalone_session_instructions: false,
            metadata,
            initial_task: Some(InitialTaskRequest {
                input: schedule.prompt.expect("session schedule has a prompt"),
                metadata: serde_json::json!({}),
            }),
            runtime_environment: BTreeMap::new(),
            ownership: Some(SessionOwnership {
                application_id: APPLICATION_ID.into(),
                reference: reference.encode(),
            }),
        })
    }

    pub async fn run_history(&self, id: &str, limit: u32) -> Result<Vec<ScheduleRunRow>> {
        self.repository.get(id).await?;
        self.repository.runs(id, limit).await
    }

    pub async fn list_runs(&self, id: &str, limit: u32) -> Result<Vec<ScheduleRunView>> {
        let mut runs = Vec::new();
        for run in self.run_history(id, limit).await? {
            let state = match &run.session_id {
                Some(id) => self
                    .control
                    .queries()
                    .get_session(id)
                    .await?
                    .map(|s| s.state),
                None => None,
            };
            let workflow_progress = match &run.workflow_id {
                Some(id) => self.workflow_progress(id).await?,
                None => None,
            };
            runs.push(ScheduleRunView {
                run_id: run.run_id,
                scheduled_for: run.scheduled_for,
                session_id: run.session_id,
                session_state: state,
                workflow_id: run.workflow_id,
                skip_reason: run.skip_reason,
                workflow_progress,
            });
        }
        Ok(runs)
    }

    pub async fn recover(&self) -> Result<()> {
        let queries = self.control.queries();
        let commands = self.control.session_commands().with_origin(
            pontia_agent_control::CommandOrigin::application(APPLICATION_ID),
        );
        for session in queries.list_owned_sessions(APPLICATION_ID).await? {
            let Some(owner) = queries.session_ownership(&session).await? else {
                continue;
            };
            let Ok(reference) = RunReference::decode(&owner.reference) else {
                tracing::warn!(%session, reference=%owner.reference, "Invalid schedule run reference");
                continue;
            };
            let _lock = self.runtime.lock(reference.schedule_id()).await;
            match self.repository.get(reference.schedule_id()).await {
                Ok(_) => {
                    self.repository.record_run(&reference, &session).await?;
                }
                Err(Error::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
            let Some(snapshot) = queries.session_snapshot(&session).await? else {
                continue;
            };
            if snapshot.state != "exited" {
                if snapshot.has_unsettled_input || !snapshot.turns.is_empty() {
                    commands.exit_when_done(&session).await?;
                } else {
                    commands.terminate_session(&session).await?;
                }
            }
        }
        self.recover_workflows().await
    }
}
