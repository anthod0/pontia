use super::ScheduleService;
use crate::{
    APPLICATION_ID, OverlapPolicy, RunReference, ScheduleRow, ScheduleRunRow, WorkflowProgress,
    repository::RunOutcome,
};
use pontia_agent_control::workspaces::require_active_workspace_id;
use pontia_core::{Error, Result, SessionMode};
use pontia_workflow::{
    OriginWorkflowRequest, WorkflowControlService, WorkflowOrigin, WorkflowQueryService,
    WorkflowScheduler,
};

pub(super) fn workflow_error(err: pontia_workflow::Error) -> Error {
    match err {
        pontia_workflow::Error::Pontia(error) => error,
        other => Error::Domain(other.to_string()),
    }
}

impl ScheduleService {
    pub(super) async fn trigger_workflow(
        &self,
        schedule: ScheduleRow,
        reference: &RunReference,
        force: bool,
    ) -> Result<ScheduleRunRow> {
        let workflows = self.workflow_state()?;
        let queries = WorkflowQueryService::new(workflows.clone());
        let origin_ref = reference.encode();
        if let Some(id) = queries
            .find_by_origin(APPLICATION_ID, &origin_ref)
            .await
            .map_err(workflow_error)?
        {
            return self
                .repository
                .record_outcome(reference, RunOutcome::Workflow(&id))
                .await;
        }
        let workspace =
            require_active_workspace_id(&self.control.db(), &schedule.workspace_id).await?;
        if !force && schedule.overlap_policy != OverlapPolicy::Allow {
            let unfinished = queries
                .list_unfinished_by_origin_prefix(
                    APPLICATION_ID,
                    &format!("{}:", reference.schedule_id()),
                )
                .await
                .map_err(workflow_error)?;
            if schedule.overlap_policy == OverlapPolicy::Skip && !unfinished.is_empty() {
                return self
                    .repository
                    .record_outcome(reference, RunOutcome::Overlap)
                    .await;
            }
            let control = WorkflowControlService::new(workflows.clone(), &self.control);
            for workflow in unfinished {
                if let Err(error) = control.cancel(&workflow.workflow_id).await {
                    // A finishing node can complete the workflow between the query and cancellation.
                    if matches!(
                        error,
                        pontia_workflow::Error::Pontia(Error::StateConflict(_))
                    ) && queries
                        .get_workflow(&workflow.workflow_id)
                        .await
                        .map_err(workflow_error)?
                        .is_some_and(|view| matches!(view.state.as_str(), "completed" | "failed"))
                    {
                        continue;
                    }
                    return Err(workflow_error(error));
                }
            }
        }
        let target = schedule.delivery_target();
        let spec = schedule
            .workflow_spec
            .expect("workflow schedule has a spec");
        let id = WorkflowScheduler::new(workflows.clone(), self.control.clone())
            .run_from_origin(OriginWorkflowRequest {
                workflow_id: format!("wf_{}", uuid::Uuid::now_v7()),
                origin: WorkflowOrigin {
                    application_id: APPLICATION_ID.into(),
                    reference: origin_ref,
                },
                target,
                session_mode: Some(SessionMode::Yolo),
                title: spec.title,
                nodes: spec.nodes,
                cwd: workspace.canonical_path,
            })
            .await
            .map_err(workflow_error)?;
        self.repository
            .record_outcome(reference, RunOutcome::Workflow(&id))
            .await
    }

    pub async fn workflow_progress(&self, id: &str) -> Result<Option<WorkflowProgress>> {
        Ok(WorkflowQueryService::new(self.workflow_state()?.clone())
            .get_workflow(id)
            .await
            .map_err(workflow_error)?
            .map(|view| WorkflowProgress {
                state: view.state,
                completed: view.agent_completed_count,
                total: view.agent_total_count,
            }))
    }

    pub(super) async fn recover_workflows(&self) -> Result<()> {
        let Some(workflows) = &self.workflows else {
            return Ok(());
        };
        let control = WorkflowControlService::new(workflows.clone(), &self.control);
        for workflow in WorkflowQueryService::new(workflows.clone())
            .list_by_origin(APPLICATION_ID)
            .await
            .map_err(workflow_error)?
        {
            let Some(reference) = workflow
                .origin_ref
                .as_deref()
                .and_then(|r| RunReference::decode(r).ok())
            else {
                continue;
            };
            let _lock = self.runtime.lock(reference.schedule_id()).await;
            if workflow.state == "pending" {
                control
                    .fail_pending(
                        &workflow.workflow_id,
                        "Scheduled Workflow startup was interrupted",
                    )
                    .await
                    .map_err(workflow_error)?;
            }
            match self.repository.get(reference.schedule_id()).await {
                Ok(_) => {
                    self.repository
                        .record_outcome(&reference, RunOutcome::Workflow(&workflow.workflow_id))
                        .await?;
                }
                Err(Error::NotFound(_)) => {}
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }
}
