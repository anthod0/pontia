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
            "SELECT e.*, w.title, w.target_kind, w.target_application_id, w.target_id
             FROM workflow_events e JOIN workflows w USING(workflow_id)
             WHERE e.sequence > w.last_report_sequence AND e.event_type IN
                   ('workflow.blocked','workflow.completed','workflow.failed')
             ORDER BY e.workflow_id, e.sequence",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn advance_report_cursor(
        &self,
        workflow_id: &str,
        sequence: i64,
    ) -> Result<()> {
        sqlx::query("UPDATE workflows SET last_report_sequence=MAX(last_report_sequence,?) WHERE workflow_id=?")
            .bind(sequence).bind(workflow_id).execute(&self.pool).await?;
        Ok(())
    }
}
