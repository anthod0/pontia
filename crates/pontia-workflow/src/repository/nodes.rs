use pontia_core::{Error, Result};

use super::WorkflowState;

impl WorkflowState {
    pub async fn bind_node_session(&self, node_id: &str, session_id: &str) -> Result<()> {
        let workflow_id: Option<String> = sqlx::query_scalar(
            r#"UPDATE workflow_nodes
               SET session_id = ?, activating = 0
               WHERE node_id = ?
                 AND session_id IS NULL
                 AND EXISTS (
                     SELECT 1 FROM workflows
                     WHERE workflows.workflow_id = workflow_nodes.workflow_id
                 )
               RETURNING workflow_id"#,
        )
        .bind(session_id)
        .bind(node_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(workflow_id) = workflow_id else {
            return Err(Error::StateConflict(format!(
                "workflow node {node_id} is missing or already has a session"
            )));
        };
        self.notify_changed(&workflow_id);
        Ok(())
    }

    pub async fn claim_node_activation(&self, workflow_id: &str, node_id: &str) -> Result<bool> {
        let result = sqlx::query(
            r#"UPDATE workflow_nodes
               SET activating = 1
               WHERE node_id = ? AND workflow_id = ?
                 AND activating = 0 AND session_id IS NULL
                 AND completed_at IS NULL AND blocked_reason IS NULL AND failure_message IS NULL
                 AND EXISTS (
                     SELECT 1 FROM workflows
                     WHERE workflows.workflow_id = workflow_nodes.workflow_id
                       AND workflows.state = 'running'
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM workflow_nodes blocked
                     WHERE blocked.workflow_id = workflow_nodes.workflow_id
                       AND blocked.blocked_reason IS NOT NULL
                 )"#,
        )
        .bind(node_id)
        .bind(workflow_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 1 {
            self.notify_changed(workflow_id);
        }
        Ok(result.rows_affected() == 1)
    }

    pub async fn finish_node_activation(&self, node_id: &str, session_id: &str) -> Result<String> {
        let state = self
            .finish_node_activation_inner(node_id, session_id)
            .await?;
        let node = self
            .get_node(node_id)
            .await?
            .expect("activated workflow node must exist");
        self.notify_changed(&node.workflow_id);
        Ok(state)
    }

    pub(crate) async fn finish_node_activation_silently(
        &self,
        node_id: &str,
        session_id: &str,
    ) -> Result<String> {
        self.finish_node_activation_inner(node_id, session_id).await
    }

    async fn finish_node_activation_inner(
        &self,
        node_id: &str,
        session_id: &str,
    ) -> Result<String> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let node_result = sqlx::query(
            r#"UPDATE workflow_nodes
               SET session_id = ?, activating = 0
               WHERE node_id = ?
                 AND activating = 1
                 AND session_id IS NULL"#,
        )
        .bind(session_id)
        .bind(node_id)
        .execute(&mut *tx)
        .await?;
        if node_result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow node {node_id} is not a claimed activation"
            )));
        }
        let state: String = sqlx::query_scalar(
            "SELECT w.state FROM workflows w JOIN workflow_nodes n ON n.workflow_id=w.workflow_id WHERE n.node_id=?",
        )
        .bind(node_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(state)
    }

    pub async fn release_node_activation(&self, workflow_id: &str, node_id: &str) -> Result<()> {
        let result = sqlx::query("UPDATE workflow_nodes SET activating=0 WHERE workflow_id=? AND node_id=? AND activating=1 AND session_id IS NULL")
        .bind(workflow_id)
        .bind(node_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 1 {
            self.notify_changed(workflow_id);
        }
        Ok(())
    }

    pub async fn release_workflow_activations(&self, workflow_id: &str) -> Result<()> {
        let result = sqlx::query(
            "UPDATE workflow_nodes SET activating=0 WHERE workflow_id=? AND activating=1 AND session_id IS NULL",
        )
        .bind(workflow_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() > 0 {
            self.notify_changed(workflow_id);
        }
        Ok(())
    }

    pub async fn active_session_ids(&self, workflow_id: &str) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT session_id FROM workflow_nodes WHERE workflow_id=? AND session_id IS NOT NULL AND completed_at IS NULL AND blocked_reason IS NULL AND failure_message IS NULL ORDER BY step_index",
        )
        .bind(workflow_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn record_reply(&self, node_id: &str, reply: &str) -> Result<()> {
        let workflow_id: Option<String> = sqlx::query_scalar("UPDATE workflow_nodes SET final_reply=?, completed_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
            WHERE node_id=? AND final_reply IS NULL AND blocked_reason IS NULL
            AND EXISTS (SELECT 1 FROM workflows w WHERE w.workflow_id=workflow_nodes.workflow_id AND w.state='running')
            RETURNING workflow_id")
            .bind(reply).bind(node_id).fetch_optional(&self.pool).await?;
        let Some(workflow_id) = workflow_id else {
            return Err(Error::StateConflict(format!(
                "workflow node {node_id} cannot complete"
            )));
        };
        self.notify_changed(&workflow_id);
        Ok(())
    }
}
