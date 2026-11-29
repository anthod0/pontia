use pontia_core::Result;
use pontia_core::delivery::DeliveryTarget;

use super::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};

impl WorkflowState {
    pub async fn create_definition(
        &self,
        workflow: CreateWorkflowRecord,
        nodes: Vec<CreateWorkflowNodeRecord>,
    ) -> Result<()> {
        let ownership = self
            .queries
            .session_ownership(&workflow.initiator_session_id)
            .await?;
        let target = if let Some(owner) = &ownership
            && let Some(id) = (self.application_target)(owner)
        {
            DeliveryTarget::Application {
                application_id: owner.application_id.clone(),
                target_id: id.to_owned(),
            }
        } else {
            DeliveryTarget::Session {
                session_id: workflow.initiator_session_id.clone(),
            }
        };
        self.create_definition_for_target(workflow, nodes, target)
            .await
    }

    pub(crate) async fn create_definition_for_target(
        &self,
        workflow: CreateWorkflowRecord,
        nodes: Vec<CreateWorkflowNodeRecord>,
        target: DeliveryTarget,
    ) -> Result<()> {
        let (kind, application, id) = super::target_columns(&target);
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            r#"INSERT INTO workflows (workflow_id, title, cwd, state, initiator_session_id, target_kind, target_application_id, target_id)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(workflow.workflow_id)
        .bind(workflow.title)
        .bind(workflow.cwd)
        .bind(workflow.state)
        .bind(&workflow.initiator_session_id)
        .bind(kind)
        .bind(application)
        .bind(id)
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
        Ok(())
    }

    pub async fn create_workflow(&self, workflow: CreateWorkflowRecord) -> Result<()> {
        self.create_definition(workflow, Vec::new()).await
    }

    pub async fn create_node(&self, node: CreateWorkflowNodeRecord) -> Result<()> {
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
        Ok(())
    }
}
