use crate::{
    CreateSchedule, ScheduleRow, ScheduleView, UpdateSchedule, cron::Cron,
    repository::ScheduleRepository, utc_millis,
};
use jiff::Timestamp;
use pontia_agent_control::{AgentControl, workspaces::require_active_workspace_id};
use pontia_core::{Error, Result};

mod execution;
mod workflow;
use crate::scheduler::ScheduleRuntime;
use crate::{ScheduleKind, SchedulePromptPatch, WorkflowSpec};
pub(crate) use execution::TriggerOrigin;
use pontia_workflow::WorkflowState;
use std::sync::Arc;

#[derive(Clone)]
pub struct ScheduleService {
    workflows: Option<WorkflowState>,
    pub(crate) runtime: Arc<ScheduleRuntime>,
    pub(crate) control: AgentControl,
    pub(crate) repository: ScheduleRepository,
}

impl WorkflowSpec {
    fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty() {
            return Err(Error::Domain("Workflow title is required".into()));
        }
        pontia_workflow::validate_node_definitions(&self.nodes).map_err(workflow::workflow_error)
    }
}

impl CreateSchedule {
    pub fn with_steps(mut self, spec: WorkflowSpec) -> Result<Self> {
        if let [node] = spec.nodes.as_slice() {
            spec.validate()?;
            self.kind = ScheduleKind::Session;
            self.profile_id = Some(node.execution_profile_id.clone());
            self.prompt = Some(node.instructions.clone());
            self.workflow_spec = None;
        } else {
            self.kind = ScheduleKind::Workflow;
            self.profile_id = None;
            self.prompt = None;
            self.workflow_spec = Some(spec);
        }
        Ok(self)
    }
}

impl ScheduleService {
    pub fn new(control: AgentControl) -> Self {
        Self {
            workflows: None,
            runtime: Arc::default(),
            repository: ScheduleRepository::new(control.db()),
            control,
        }
    }

    pub fn with_workflows(mut self, workflows: WorkflowState) -> Self {
        self.workflows = Some(workflows);
        self
    }

    fn workflow_state(&self) -> Result<&WorkflowState> {
        self.workflows
            .as_ref()
            .ok_or_else(|| Error::Unavailable("Workflow service unavailable".into()))
    }

    pub async fn create(&self, request: CreateSchedule) -> Result<String> {
        if request.delivery_target_id.trim().is_empty() {
            return Err(Error::Domain("delivery target ID is required".into()));
        }
        if request.delivery_topic_id.is_some()
            && request.delivery_target_kind != crate::DeliveryTargetKind::Bot
        {
            return Err(Error::Domain("Topic delivery requires a Bot target".into()));
        }
        self.validate(
            &request.cron_expr,
            request.kind,
            request.profile_id.as_deref(),
            &request.workspace_id,
            request.prompt.as_deref(),
            request.workflow_spec.as_ref(),
        )
        .await?;
        let id = self.repository.create(&request).await?;
        self.runtime.wakeup.notify_one();
        Ok(id)
    }

    async fn validate(
        &self,
        expr: &str,
        kind: ScheduleKind,
        profile_id: Option<&str>,
        workspace_id: &str,
        prompt: Option<&str>,
        spec: Option<&WorkflowSpec>,
    ) -> Result<()> {
        Cron::parse(expr)?;
        require_active_workspace_id(&self.control.db(), workspace_id).await?;
        match (kind, profile_id, prompt, spec) {
            (ScheduleKind::Session, Some(profile), Some(prompt), None) if !prompt.trim().is_empty() => {
                self.validate_profile(profile).await
            }
            (ScheduleKind::Workflow, None, None, Some(spec)) => {
                self.workflow_state()?;
                spec.validate()?;
                for node in &spec.nodes {
                    self.validate_profile(&node.execution_profile_id).await?;
                }
                Ok(())
            }
            _ => Err(Error::Domain("Session schedules require profile_id and prompt. Workflow schedules require workflow_spec.".into())),
        }
    }

    async fn validate_profile(&self, profile_id: &str) -> Result<()> {
        let profiles = self.control.agent_profiles();
        let profile = profiles.resolve_launch(profile_id).await?;
        let (Some(client), Some(key)) = (profile.client_type, profile.client_key) else {
            return Err(Error::Domain(format!(
                "Agent Profile {profile_id} must specify a Client"
            )));
        };
        if let Some(reason) = profiles
            .launch_client_unavailable_reason(&client, &key, true)
            .await?
        {
            return Err(Error::Unsupported(reason));
        }
        Ok(())
    }

    pub async fn list(&self) -> Result<Vec<ScheduleRow>> {
        self.repository.list().await
    }

    pub async fn show(&self, id: &str) -> Result<ScheduleView> {
        self.describe(self.repository.get(id).await?).await
    }

    pub async fn describe(&self, schedule: ScheduleRow) -> Result<ScheduleView> {
        let next_run_at = if schedule.enabled {
            Some(utc_millis(
                Cron::parse(&schedule.cron_expr)?.next_after(Timestamp::now())?,
            ))
        } else {
            None
        };
        let last_run = self.repository.runs(&schedule.schedule_id, 1).await?.pop();
        Ok(ScheduleView {
            schedule,
            next_run_at,
            last_run,
        })
    }

    pub async fn update(&self, id: &str, patch: UpdateSchedule) -> Result<()> {
        if patch == UpdateSchedule::default() {
            return Err(Error::Domain(
                "schedule update requires at least one field".into(),
            ));
        }
        let _lock = self.runtime.lock(id).await;
        let row = self.repository.get(id).await?;
        self.save_update(id, &row, patch).await
    }

    pub async fn update_prompts(&self, id: &str, edits: SchedulePromptPatch) -> Result<()> {
        let _lock = self.runtime.lock(id).await;
        let mut row = self.repository.get(id).await?;
        let mut patch = UpdateSchedule::default();
        match (row.kind, edits) {
            (ScheduleKind::Session, SchedulePromptPatch::Session { prompt, profile_id }) => {
                if prompt.is_none() && profile_id.is_none() {
                    return Err(Error::Domain("Expected prompt or profile_id".into()));
                }
                patch.prompt = prompt;
                patch.profile_id = profile_id;
            }
            (ScheduleKind::Workflow, SchedulePromptPatch::Workflow { nodes }) => {
                let mut spec = row
                    .workflow_spec
                    .take()
                    .ok_or_else(|| Error::Domain("Missing workflow definition".into()))?;
                if nodes.is_empty() {
                    return Err(Error::Domain("At least one node is required".into()));
                }
                let mut seen = std::collections::HashSet::new();
                for edit in nodes {
                    let node = spec
                        .nodes
                        .iter_mut()
                        .find(|node| node.id == edit.id)
                        .ok_or_else(|| Error::Domain(format!("Unknown node {}", edit.id)))?;
                    if !seen.insert(edit.id) {
                        return Err(Error::Domain("Duplicate node id".into()));
                    }
                    if edit.instructions.is_none() && edit.execution_profile_id.is_none() {
                        return Err(Error::Domain(
                            "Expected instructions or execution_profile_id".into(),
                        ));
                    }
                    if let Some(instructions) = edit.instructions {
                        node.instructions = instructions;
                    }
                    if let Some(profile) = edit.execution_profile_id {
                        node.execution_profile_id = profile;
                    }
                }
                if spec
                    .nodes
                    .iter()
                    .any(|node| node.instructions.trim().is_empty())
                {
                    return Err(Error::Domain("Node instructions must not be blank".into()));
                }
                patch.workflow_spec = Some(spec);
            }
            _ => {
                return Err(Error::Domain(
                    "Update fields do not match schedule kind".into(),
                ));
            }
        }
        self.save_update(id, &row, patch).await
    }

    async fn save_update(&self, id: &str, row: &ScheduleRow, patch: UpdateSchedule) -> Result<()> {
        if patch.kind.is_some_and(|kind| kind != row.kind) {
            return Err(Error::Domain("Cannot change schedule kind".into()));
        }
        self.validate(
            patch.cron_expr.as_deref().unwrap_or(&row.cron_expr),
            row.kind,
            patch.profile_id.as_deref().or(row.profile_id.as_deref()),
            patch.workspace_id.as_deref().unwrap_or(&row.workspace_id),
            patch.prompt.as_deref().or(row.prompt.as_deref()),
            patch.workflow_spec.as_ref().or(row.workflow_spec.as_ref()),
        )
        .await?;
        self.repository.update(id, &patch).await?;
        self.runtime.wakeup.notify_one();
        Ok(())
    }

    pub async fn enable(&self, id: &str) -> Result<()> {
        self.repository.set_enabled(id, true).await?;
        self.runtime.wakeup.notify_one();
        Ok(())
    }
    pub async fn disable_for_bot(
        db: &mut sqlx::SqliteConnection,
        bot: &str,
        topic: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE schedules SET enabled=0, updated_at=? WHERE enabled AND delivery_target_kind='bot'
            AND delivery_target_id=? AND (?3 IS NULL OR delivery_topic_id=?3)")
            .bind(utc_millis(Timestamp::now())).bind(bot).bind(topic).execute(db).await?;
        Ok(())
    }

    pub async fn disable(&self, id: &str) -> Result<()> {
        self.repository.set_enabled(id, false).await?;
        self.runtime.wakeup.notify_one();
        Ok(())
    }
    pub async fn delete(&self, id: &str) -> Result<()> {
        let _lock = self.runtime.lock(id).await;
        self.repository.delete(id).await?;
        self.runtime.wakeup.notify_one();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
