use crate::models::{WorkflowNodeRow, WorkflowRow};
use pontia_core::delivery::DeliveryTarget;
use pontia_core::time::utc_now;
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::WorkflowQueryService;
use crate::{Error, Result, WorkflowOrigin};

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowListItemView {
    pub workflow_id: String,
    pub title: String,
    pub state: String,
    pub initiator_session_id: Option<String>,
    pub origin: Option<WorkflowOrigin>,
    pub failure_message: Option<String>,
    pub failure: Option<pontia_core::domain::FailureInfo>,
    pub agent_completed_count: usize,
    pub agent_active_count: usize,
    pub agent_total_count: usize,
    pub current_phase_name: Option<String>,
    pub node_statuses: Vec<WorkflowListNodeStatusView>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub cancelled_at: Option<String>,
    pub definition_revision: i64,
    pub created_at: String,
    pub updated_at: String,
    pub elapsed_ms: u64,
    pub observation_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowListNodeStatusView {
    pub id: String,
    pub node_id: String,
    pub status: WorkflowAgentStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowDetailView {
    pub workflow_id: String,
    pub title: String,
    pub state: String,
    pub initiator_session_id: Option<String>,
    pub origin: Option<WorkflowOrigin>,
    pub failure_message: Option<String>,
    pub failure: Option<pontia_core::domain::FailureInfo>,
    pub cwd: String,
    pub blocked_reason: Option<String>,
    pub agent_completed_count: usize,
    pub agent_total_count: usize,
    pub active_node_ids: Vec<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub cancelled_at: Option<String>,
    pub definition_revision: i64,
    pub created_at: String,
    pub updated_at: String,
    pub elapsed_ms: u64,
    pub nodes: Vec<WorkflowNodeView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowNodeView {
    pub id: String,
    pub node_id: String,
    pub depends_on: Vec<String>,
    pub phase: String,
    pub title: String,
    pub instructions: String,
    pub execution_profile_id: Option<String>,
    pub execution_profile_name: Option<String>,
    pub client_type: Option<String>,
    pub client_key: Option<String>,
    pub model: Option<String>,
    pub status: WorkflowAgentStatus,
    pub session_id: Option<String>,
    pub session_state: Option<String>,
    pub completed_at: Option<String>,
    pub final_reply: Option<String>,
    pub blocked_reason: Option<String>,
    pub failure_message: Option<String>,
    pub failure: Option<pontia_core::domain::FailureInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowAgentStatus {
    Pending,
    Starting,
    Running,
    WaitingForInteraction,
    Paused,
    Blocked,
    Cancelled,
    Completed,
    Failed,
    Unknown,
}

fn valid_nodes(nodes: &[WorkflowNodeRow]) -> bool {
    !nodes.is_empty() && nodes.iter().all(|node| !node.phase.trim().is_empty())
}

impl WorkflowQueryService {
    pub async fn list_unfinished_workflows(
        &self,
        limit: u32,
        target: &DeliveryTarget,
        initiator_session_ids: &[String],
    ) -> Result<Vec<WorkflowDetailView>> {
        let workflows = self
            .workflows
            .list_unfinished_workflows(limit, target, initiator_session_ids)
            .await?;
        let mut details = Vec::with_capacity(workflows.len());
        for workflow in workflows {
            details.push(
                self.get_workflow(&workflow.workflow_id)
                    .await?
                    .ok_or_else(|| Error::InvalidObservation(workflow.workflow_id))?,
            );
        }
        Ok(details)
    }

    pub async fn list_workflows(
        &self,
        limit: u32,
        target: Option<&DeliveryTarget>,
        initiator_session_id: Option<&str>,
    ) -> Result<Vec<WorkflowListItemView>> {
        let workflows = self
            .workflows
            .list_workflows(limit, target, initiator_session_id)
            .await?;
        let mut views = Vec::with_capacity(workflows.len());
        for workflow in workflows {
            let nodes = self.workflows.list_nodes(&workflow.workflow_id).await?;
            if valid_nodes(&nodes) {
                let node_statuses = self.list_node_statuses(&workflow, &nodes).await?;
                views.push(list_item(workflow, &nodes, node_statuses, None));
            } else {
                views.push(list_item(
                    workflow,
                    &nodes,
                    Vec::new(),
                    Some("invalid_definition".to_string()),
                ));
            }
        }
        Ok(views)
    }

    pub async fn get_workflow(&self, workflow_id: &str) -> Result<Option<WorkflowDetailView>> {
        let Some(workflow) = self.workflows.get_workflow(workflow_id).await? else {
            return Ok(None);
        };
        let nodes = self.workflows.list_nodes(workflow_id).await?;
        if !valid_nodes(&nodes) {
            return Err(Error::InvalidObservation(workflow_id.to_string()));
        }
        let active_node_ids = nodes
            .iter()
            .filter(|node| is_active_node(&workflow, node))
            .map(|node| node.node_id.clone())
            .collect();
        let mut views = Vec::with_capacity(nodes.len());
        for node in &nodes {
            let execution = match node.session_id.as_deref() {
                Some(session_id) => self.queries.session_execution_details(session_id).await?,
                None => None,
            };
            let profile = match node.execution_profile_id.as_deref() {
                Some(profile_id) => self.workflows.profiles.resolve(profile_id).await?,
                None => None,
            };
            let session = match node.session_id.as_deref() {
                Some(session_id) => self.queries.session_snapshot(session_id).await?,
                None => None,
            };
            let session_state = session.as_ref().map(|session| session.state.clone());
            let status = session_status(&workflow, node, session.as_ref());
            views.push(WorkflowNodeView {
                id: node.node_key.clone(),
                node_id: node.node_id.clone(),
                depends_on: node.depends_on.clone(),
                phase: node.phase.clone(),
                title: node.title.clone(),
                instructions: node.instructions.clone(),
                execution_profile_id: node.execution_profile_id.clone(),
                execution_profile_name: profile.as_ref().map(|profile| profile.name.clone()),
                client_type: execution
                    .as_ref()
                    .map(|execution| execution.client_type.clone())
                    .or_else(|| {
                        profile
                            .as_ref()
                            .and_then(|profile| profile.client_type.clone())
                    }),
                client_key: execution
                    .as_ref()
                    .and_then(|execution| execution.client_key.clone())
                    .or_else(|| {
                        profile
                            .as_ref()
                            .and_then(|profile| profile.client_key.clone())
                    }),
                model: execution
                    .and_then(|execution| execution.model)
                    .or_else(|| profile.and_then(|profile| profile.model)),
                status,
                session_id: node.session_id.clone(),
                session_state,
                completed_at: node.completed_at.clone(),
                final_reply: node.final_reply.clone(),
                blocked_reason: node.blocked_reason.clone(),
                failure_message: node.failure_message.clone(),
                failure: node.failure.clone(),
            });
        }
        let completed = nodes
            .iter()
            .filter(|node| node.completed_at.is_some())
            .count();
        Ok(Some(WorkflowDetailView {
            workflow_id: workflow.workflow_id.clone(),
            title: workflow.title.clone(),
            state: workflow.state.clone(),
            initiator_session_id: workflow.initiator_session_id.clone(),
            origin: workflow.origin(),
            failure_message: workflow.failure_message.clone(),
            failure: workflow.failure.clone(),
            cwd: workflow.cwd.clone(),
            blocked_reason: nodes.iter().find_map(|node| node.blocked_reason.clone()),
            agent_completed_count: completed,
            agent_total_count: nodes.len(),
            active_node_ids,
            started_at: workflow.started_at.clone(),
            completed_at: workflow.completed_at.clone(),
            cancelled_at: workflow.cancelled_at.clone(),
            definition_revision: workflow.definition_revision,
            created_at: workflow.created_at.clone(),
            updated_at: workflow.updated_at.clone(),
            elapsed_ms: elapsed_ms(&workflow),
            nodes: views,
        }))
    }

    async fn list_node_statuses(
        &self,
        workflow: &WorkflowRow,
        nodes: &[WorkflowNodeRow],
    ) -> Result<Vec<WorkflowListNodeStatusView>> {
        let mut statuses = Vec::with_capacity(nodes.len());
        for node in nodes {
            let session = match node.session_id.as_deref() {
                Some(session_id) => self.queries.session_snapshot(session_id).await?,
                None => None,
            };
            statuses.push(WorkflowListNodeStatusView {
                id: node.node_key.clone(),
                node_id: node.node_id.clone(),
                status: session_status(workflow, node, session.as_ref()),
            });
        }
        Ok(statuses)
    }
}

fn list_item(
    workflow: WorkflowRow,
    nodes: &[WorkflowNodeRow],
    node_statuses: Vec<WorkflowListNodeStatusView>,
    observation_error: Option<String>,
) -> WorkflowListItemView {
    let valid = observation_error.is_none();
    let active = if valid {
        nodes
            .iter()
            .filter(|node| is_active_node(&workflow, node))
            .count()
    } else {
        0
    };
    let current_phase_name = if valid {
        current_node(nodes).map(|node| node.phase.clone())
    } else {
        None
    };
    WorkflowListItemView {
        workflow_id: workflow.workflow_id.clone(),
        title: workflow.title.clone(),
        state: workflow.state.clone(),
        initiator_session_id: workflow.initiator_session_id.clone(),
        origin: workflow.origin(),
        failure_message: workflow.failure_message.clone(),
        failure: workflow.failure.clone(),
        agent_completed_count: nodes
            .iter()
            .filter(|node| node.completed_at.is_some())
            .count(),
        agent_active_count: active,
        agent_total_count: nodes.len(),
        current_phase_name,
        node_statuses,
        started_at: workflow.started_at.clone(),
        completed_at: workflow.completed_at.clone(),
        cancelled_at: workflow.cancelled_at.clone(),
        definition_revision: workflow.definition_revision,
        created_at: workflow.created_at.clone(),
        updated_at: workflow.updated_at.clone(),
        elapsed_ms: elapsed_ms(&workflow),
        observation_error,
    }
}

fn current_node(nodes: &[WorkflowNodeRow]) -> Option<&WorkflowNodeRow> {
    nodes
        .iter()
        .find(|node| node.completed_at.is_none())
        .or_else(|| nodes.last())
}

fn session_status(
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    session: Option<&pontia_agent_control::queries::SessionSnapshot>,
) -> WorkflowAgentStatus {
    derive_status(
        workflow,
        node,
        session.map(|s| s.state.as_str()),
        session.and_then(crate::models::interrupted_turn),
    )
}

fn derive_status(
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    session_state: Option<&str>,
    interrupted_turn: Option<&str>,
) -> WorkflowAgentStatus {
    if node.blocked_reason.is_some() {
        return WorkflowAgentStatus::Blocked;
    }
    if node.failure_message.is_some() {
        return WorkflowAgentStatus::Failed;
    }
    if node.completed_at.is_some() {
        return WorkflowAgentStatus::Completed;
    }
    if workflow.state == "cancelled" {
        return WorkflowAgentStatus::Cancelled;
    }
    if node.session_id.is_some() && session_state.is_none() {
        return WorkflowAgentStatus::Unknown;
    }
    if node.activating {
        return WorkflowAgentStatus::Starting;
    }
    if node.session_id.is_none() {
        return WorkflowAgentStatus::Pending;
    }
    if workflow.state == "failed" {
        return WorkflowAgentStatus::Cancelled;
    }
    if matches!(workflow.state.as_str(), "paused" | "blocked")
        && session_state == Some("interrupted")
    {
        return WorkflowAgentStatus::Paused;
    }
    match session_state {
        Some("created" | "starting") => WorkflowAgentStatus::Starting,
        Some("busy") => WorkflowAgentStatus::Running,
        Some("waiting_for_interaction") => WorkflowAgentStatus::WaitingForInteraction,
        Some("interrupted")
            if workflow.state == "running"
                && interrupted_turn.is_some()
                && interrupted_turn == node.pause_turn_id.as_deref() =>
        {
            WorkflowAgentStatus::Running
        }
        Some("interrupted" | "error" | "exited") => WorkflowAgentStatus::Failed,
        Some("idle") => WorkflowAgentStatus::Running,
        _ => WorkflowAgentStatus::Unknown,
    }
}

fn is_active_node(workflow: &WorkflowRow, node: &WorkflowNodeRow) -> bool {
    match workflow.state.as_str() {
        "failed" => node.failure_message.is_some(),
        "blocked" => node.blocked_reason.is_some(),
        "running" | "paused" => {
            node.completed_at.is_none() && (node.activating || node.session_id.is_some())
        }
        _ => false,
    }
}

fn elapsed_ms(workflow: &WorkflowRow) -> u64 {
    let Some(started) = parse_time(workflow.started_at.as_deref()) else {
        return 0;
    };
    let end = match workflow.state.as_str() {
        "completed" => parse_time(workflow.completed_at.as_deref())
            .or_else(|| parse_time(Some(&workflow.updated_at))),
        "cancelled" => parse_time(workflow.cancelled_at.as_deref())
            .or_else(|| parse_time(Some(&workflow.updated_at))),
        "failed" | "blocked" => parse_time(Some(&workflow.updated_at)),
        _ => Some(utc_now()),
    }
    .unwrap_or(started);
    u64::try_from((end - started).whole_milliseconds().max(0)).unwrap_or(u64::MAX)
}

fn parse_time(value: Option<&str>) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value?, &Rfc3339).ok()
}

#[cfg(test)]
mod tests;
