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
        let workflow_id: Option<String> = sqlx::query_scalar(
            "UPDATE workflow_nodes SET blocked_reason=?1
             WHERE node_id=?2 AND session_id=?3 AND completed_at IS NULL
               AND (blocked_reason IS NULL OR blocked_reason=?1)
               AND EXISTS (SELECT 1 FROM workflows w WHERE w.workflow_id=workflow_nodes.workflow_id AND w.state='running')
             RETURNING workflow_id"
        )
        .bind(reason)
        .bind(node_id)
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(workflow_id) = workflow_id else {
            return Err(Error::StateConflict(
                "Blocking requires an active workflow node".into(),
            ));
        };
        self.notify_changed(&workflow_id);
        Ok(())
    }

    pub(crate) async fn pending_reports(&self) -> Result<Vec<crate::delivery::PendingReport>> {
        Ok(sqlx::query_as(
            "SELECT workflow_id, title, state, failure_message, cancelled_at, report_revision, origin_application_id, origin_ref, target_kind, target_application_id, target_id
             FROM workflows WHERE delivered_report_revision < report_revision AND state IN ('blocked','completed','failed','cancelled')",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn settle_report(&self, workflow_id: &str, revision: i64) -> Result<()> {
        sqlx::query(
            "UPDATE workflows SET delivered_report_revision=? WHERE workflow_id=? AND report_revision=? AND delivered_report_revision < ?",
        )
            .bind(revision)
            .bind(workflow_id)
            .bind(revision)
            .bind(revision)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
