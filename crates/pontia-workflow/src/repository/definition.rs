use pontia_core::delivery::DeliveryTarget;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use crate::{
    EditWorkflowOutcome, EditWorkflowRequest, Error, Result, WorkflowNodeDefinition,
    WorkflowNodeUpdate,
    models::WorkflowNodeRow,
    validation::{validate_node_definitions, validate_node_id},
};

impl WorkflowState {
    pub async fn create_definition(
        &self,
        workflow: CreateWorkflowRecord,
        nodes: Vec<CreateWorkflowNodeRecord>,
    ) -> Result<()> {
        let initiator = workflow.initiator_session_id.as_deref().ok_or_else(|| {
            Error::InvalidDefinition(
                "Workflow without an initiating Session requires a delivery target".into(),
            )
        })?;
        let ownership = self.queries.session_ownership(initiator).await?;
        let target = if let Some(owner) = &ownership
            && let Some(id) = (self.application_target)(owner)
        {
            DeliveryTarget::Application {
                application_id: owner.application_id.clone(),
                target_id: id.to_owned(),
            }
        } else {
            DeliveryTarget::Session {
                session_id: initiator.to_owned(),
            }
        };
        self.create_definition_for_target(workflow, nodes, target, None, None)
            .await
    }

    pub(crate) async fn create_definition_for_target(
        &self,
        workflow: CreateWorkflowRecord,
        nodes: Vec<CreateWorkflowNodeRecord>,
        target: DeliveryTarget,
        origin: Option<&crate::WorkflowOrigin>,
        mode: Option<pontia_core::SessionMode>,
    ) -> Result<()> {
        let (kind, application, id) = super::target_columns(&target);
        let workflow_id = workflow.workflow_id.clone();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            r#"INSERT INTO workflows (workflow_id, title, cwd, state, initiator_session_id, target_kind, target_application_id, target_id, origin_application_id, origin_ref, session_mode)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(workflow.workflow_id)
        .bind(workflow.title)
        .bind(workflow.cwd)
        .bind(workflow.state)
        .bind(&workflow.initiator_session_id)
        .bind(kind)
        .bind(application)
        .bind(id)
        .bind(origin.map(|o| &o.application_id))
        .bind(origin.map(|o| &o.reference))
        .bind(mode)
        .execute(&mut *tx)
        .await?;
        for node in nodes {
            sqlx::query(
                r#"INSERT INTO workflow_nodes
                   (node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions, execution_profile_id)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
            )
            .bind(node.node_id)
            .bind(node.workflow_id)
            .bind(node.node_key)
            .bind(serde_json::to_string(&node.depends_on)?)
            .bind(node.step_index)
            .bind(node.phase)
            .bind(node.title)
            .bind(node.instructions)
            .bind(node.execution_profile_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.notify_changed(&workflow_id);
        Ok(())
    }

    pub async fn create_workflow(&self, workflow: CreateWorkflowRecord) -> Result<()> {
        self.create_definition(workflow, Vec::new()).await
    }

    pub async fn create_node(&self, node: CreateWorkflowNodeRecord) -> Result<()> {
        let workflow_id = node.workflow_id.clone();
        sqlx::query(
            r#"INSERT INTO workflow_nodes
               (node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions, execution_profile_id)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(node.node_id)
        .bind(node.workflow_id)
        .bind(node.node_key)
        .bind(serde_json::to_string(&node.depends_on)?)
        .bind(node.step_index)
        .bind(node.phase)
        .bind(node.title)
        .bind(node.instructions)
        .bind(node.execution_profile_id)
        .execute(&self.pool)
        .await?;
        self.notify_changed(&workflow_id);
        Ok(())
    }

    pub(crate) async fn edit_definition(
        &self,
        workflow_id: &str,
        request: EditWorkflowRequest,
    ) -> Result<(EditWorkflowOutcome, Vec<String>)> {
        if request.expected_revision < 1 {
            return Err(Error::InvalidDefinition(
                "expected_revision must be at least 1".into(),
            ));
        }
        let operations = EditOperations::parse(request)?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let workflow = sqlx::query_as::<_, (String, i64)>(
            "SELECT state, definition_revision FROM workflows WHERE workflow_id=?",
        )
        .bind(workflow_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
        match workflow.0.as_str() {
            "paused" | "blocked" => {}
            "running" => {
                return Err(pontia_core::Error::StateConflict(format!(
                    "workflow {workflow_id} must be paused before editing; pause it first"
                ))
                .into());
            }
            state => {
                return Err(pontia_core::Error::StateConflict(format!(
                    "workflow {workflow_id} cannot be edited from {state}"
                ))
                .into());
            }
        }
        if workflow.1 != operations.expected_revision {
            return Err(Error::RevisionConflict {
                workflow_id: workflow_id.to_string(),
                expected: operations.expected_revision,
                current: workflow.1,
            });
        }
        let activating: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM workflow_nodes WHERE workflow_id=? AND activating=1)",
        )
        .bind(workflow_id)
        .fetch_one(&mut *tx)
        .await?;
        if activating {
            return Err(pontia_core::Error::StateConflict(format!(
                "workflow {workflow_id} has a node activation in progress"
            ))
            .into());
        }
        let nodes = sqlx::query_as::<_, WorkflowNodeRow>(
            r#"SELECT node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions,
                      final_reply, blocked_reason, activating, failure_message, execution_profile_id,
                      session_id, pause_turn_id, completed_at, created_at
               FROM workflow_nodes WHERE workflow_id=? ORDER BY step_index"#,
        )
        .bind(workflow_id)
        .fetch_all(&mut *tx)
        .await?;
        let by_key = nodes
            .iter()
            .map(|node| (node.node_key.as_str(), node))
            .collect::<HashMap<_, _>>();

        let mut retired_sessions = Vec::new();
        let mut updates = Vec::with_capacity(operations.updates.len());
        for update in &operations.updates {
            let node = by_key
                .get(update.id.as_str())
                .copied()
                .ok_or_else(|| Error::WorkflowNodeNotFound(update.id.clone()))?;
            require_editable(node, &workflow.0)?;
            retired_sessions.extend(node.session_id.iter().cloned());
            let mut definition = definition_from_row(node);
            apply_update(&mut definition, update);
            normalize_definition(&mut definition);
            updates.push((node, definition));
        }
        let mut removals = Vec::with_capacity(operations.removals.len());
        for key in &operations.removals {
            let node = by_key
                .get(key.as_str())
                .copied()
                .ok_or_else(|| Error::WorkflowNodeNotFound(key.clone()))?;
            require_editable(node, &workflow.0)?;
            retired_sessions.extend(node.session_id.iter().cloned());
            removals.push(node.node_id.clone());
        }
        for node in &operations.additions {
            if by_key.contains_key(node.id.as_str()) {
                return Err(Error::InvalidDefinition(format!(
                    "Agent Node id {} already exists",
                    node.id
                )));
            }
        }

        let removed = operations
            .removals
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let updated = updates
            .iter()
            .map(|(_, definition)| (definition.id.as_str(), definition))
            .collect::<HashMap<_, _>>();
        let mut candidate = Vec::with_capacity(
            nodes.len() - operations.removals.len() + operations.additions.len(),
        );
        for node in &nodes {
            if removed.contains(node.node_key.as_str()) {
                continue;
            }
            candidate.push(updated.get(node.node_key.as_str()).map_or_else(
                || definition_from_row(node),
                |definition| (*definition).clone(),
            ));
        }
        candidate.extend(operations.additions.iter().cloned());
        validate_node_definitions(&candidate)?;

        for node_id in &removals {
            sqlx::query("DELETE FROM workflow_nodes WHERE workflow_id=? AND node_id=?")
                .bind(workflow_id)
                .bind(node_id)
                .execute(&mut *tx)
                .await?;
        }
        for (node, definition) in &updates {
            let next_id = if node.blocked_reason.is_some() {
                format!("node_{}", Uuid::now_v7())
            } else {
                node.node_id.clone()
            };
            sqlx::query(
                r#"UPDATE workflow_nodes
                   SET phase=?, title=?, instructions=?, execution_profile_id=?, depends_on=?,
                       node_id=?, session_id=NULL, blocked_reason=NULL, pause_turn_id=NULL, activating=0
                   WHERE workflow_id=? AND node_id=?"#,
            )
            .bind(&definition.phase)
            .bind(&definition.title)
            .bind(&definition.instructions)
            .bind(&definition.execution_profile_id)
            .bind(serde_json::to_string(&definition.depends_on)?)
            .bind(next_id)
            .bind(workflow_id)
            .bind(&node.node_id)
            .execute(&mut *tx)
            .await?;
        }
        let first_new_index = nodes.iter().map(|node| node.step_index).max().unwrap_or(-1) + 1;
        for (next_index, definition) in (first_new_index..).zip(&operations.additions) {
            sqlx::query(
                r#"INSERT INTO workflow_nodes
                   (node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions, execution_profile_id)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
            )
            .bind(format!("node_{}", Uuid::now_v7()))
            .bind(workflow_id)
            .bind(&definition.id)
            .bind(serde_json::to_string(&definition.depends_on)?)
            .bind(next_index)
            .bind(&definition.phase)
            .bind(&definition.title)
            .bind(&definition.instructions)
            .bind(&definition.execution_profile_id)
            .execute(&mut *tx)
            .await?;
        }
        let next_revision = operations.expected_revision + 1;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET definition_revision=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
               WHERE workflow_id=? AND state IN ('paused','blocked') AND definition_revision=?"#,
        )
        .bind(next_revision)
        .bind(workflow_id)
        .bind(operations.expected_revision)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(pontia_core::Error::StateConflict(format!(
                "workflow {workflow_id} changed while its definition was being edited"
            ))
            .into());
        }
        tx.commit().await?;
        self.notify_changed(workflow_id);
        Ok((
            EditWorkflowOutcome {
                workflow_id: workflow_id.to_string(),
                state: workflow.0,
                definition_revision: next_revision,
                updated: operations
                    .updates
                    .into_iter()
                    .map(|update| update.id)
                    .collect(),
                added: operations
                    .additions
                    .into_iter()
                    .map(|node| node.id)
                    .collect(),
                removed: operations.removals,
            },
            retired_sessions,
        ))
    }
}

struct EditOperations {
    expected_revision: i64,
    updates: Vec<WorkflowNodeUpdate>,
    additions: Vec<WorkflowNodeDefinition>,
    removals: Vec<String>,
}

impl EditOperations {
    fn parse(request: EditWorkflowRequest) -> Result<Self> {
        let mut seen = HashSet::new();
        let mut updates = request.update_nodes;
        for update in &mut updates {
            update.id = update.id.trim().to_string();
            validate_node_id(&update.id)?;
            if !seen.insert(update.id.clone()) {
                return Err(operation_conflict(&update.id));
            }
            if let Some(phase) = &mut update.phase {
                *phase = phase.trim().to_string();
            }
            if let Some(dependencies) = &mut update.depends_on {
                for dependency in dependencies {
                    *dependency = dependency.trim().to_string();
                }
            }
        }
        let mut additions = request.add_nodes;
        for node in &mut additions {
            normalize_definition(node);
            if !seen.insert(node.id.clone()) {
                return Err(operation_conflict(&node.id));
            }
        }
        let mut removals = request.remove_nodes;
        for key in &mut removals {
            *key = key.trim().to_string();
            validate_node_id(key)?;
            if !seen.insert(key.clone()) {
                return Err(operation_conflict(key));
            }
        }
        Ok(Self {
            expected_revision: request.expected_revision,
            updates,
            additions,
            removals,
        })
    }
}

fn operation_conflict(key: &str) -> Error {
    Error::InvalidDefinition(format!(
        "Agent Node id {key:?} appears in more than one edit operation"
    ))
}

fn require_editable(node: &WorkflowNodeRow, state: &str) -> Result<()> {
    let resettable = state == "blocked" && node.blocked_reason.is_some();
    if (!resettable && (node.session_id.is_some() || node.blocked_reason.is_some()))
        || node.activating
        || node.completed_at.is_some()
        || node.failure_message.is_some()
    {
        return Err(pontia_core::Error::StateConflict(format!(
            "workflow Agent Node {} has already started",
            node.node_key
        ))
        .into());
    }
    Ok(())
}

fn definition_from_row(node: &WorkflowNodeRow) -> WorkflowNodeDefinition {
    WorkflowNodeDefinition {
        id: node.node_key.clone(),
        phase: node.phase.clone(),
        title: node.title.clone(),
        instructions: node.instructions.clone(),
        execution_profile_id: node.execution_profile_id.clone().unwrap_or_default(),
        depends_on: node.depends_on.clone(),
    }
}

fn apply_update(definition: &mut WorkflowNodeDefinition, update: &WorkflowNodeUpdate) {
    if let Some(value) = &update.phase {
        definition.phase.clone_from(value);
    }
    if let Some(value) = &update.title {
        definition.title.clone_from(value);
    }
    if let Some(value) = &update.instructions {
        definition.instructions.clone_from(value);
    }
    if let Some(value) = &update.execution_profile_id {
        definition.execution_profile_id.clone_from(value);
    }
    if let Some(value) = &update.depends_on {
        definition.depends_on.clone_from(value);
    }
}

fn normalize_definition(node: &mut WorkflowNodeDefinition) {
    node.id = node.id.trim().to_string();
    node.phase = node.phase.trim().to_string();
    for dependency in &mut node.depends_on {
        *dependency = dependency.trim().to_string();
    }
}
