use super::WorkflowState;
use pontia_core::{Error, Result};

impl WorkflowState {
    pub(crate) async fn block_node(
        &self,
        node_id: &str,
        session_id: &str,
        runtime_id: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        self.queries
            .verify_active_turn(session_id, runtime_id)
            .await?;
        let result = sqlx::query(
            "UPDATE workflow_nodes SET blocked_reason=?1
             WHERE node_id=?2 AND session_id=?3 AND completed_at IS NULL
               AND (blocked_reason IS NULL OR blocked_reason=?1)
               AND EXISTS (SELECT 1 FROM workflows w WHERE w.workflow_id=workflow_nodes.workflow_id AND w.state='running')"
        )
        .bind(reason)
        .bind(node_id)
        .bind(session_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(
                "Blocking requires an active workflow node".into(),
            ));
        }
        Ok(())
    }

    pub(crate) async fn pending_reports(&self) -> Result<Vec<crate::delivery::PendingReport>> {
        Ok(sqlx::query_as(
            "SELECT workflow_id, title, state, failure_message, target_kind, target_application_id, target_id
             FROM workflows WHERE last_report_sequence=0 AND state IN ('blocked','completed','failed')",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn settle_report(&self, workflow_id: &str) -> Result<()> {
        sqlx::query("UPDATE workflows SET last_report_sequence=1 WHERE workflow_id=?")
            .bind(workflow_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
