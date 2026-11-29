use pontia_core::Result;

use crate::models::WorkflowEventRow;

use super::WorkflowState;

impl WorkflowState {
    pub(crate) async fn terminal_event_precedes_latest_resume(
        &self,
        workflow_id: &str,
        created_at: &str,
    ) -> Result<bool> {
        Ok(sqlx::query_scalar::<_, i64>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM workflow_events AS resumed
                   WHERE resumed.workflow_id = ?
                     AND resumed.event_type = 'workflow.resumed'
                     AND resumed.sequence = (
                         SELECT MAX(sequence)
                         FROM workflow_events
                         WHERE workflow_id = ? AND event_type = 'workflow.resumed'
                     )
                     AND ? <= resumed.created_at
                     AND EXISTS (
                         SELECT 1
                         FROM workflow_events AS paused
                         WHERE paused.workflow_id = resumed.workflow_id
                           AND paused.event_type = 'workflow.paused'
                           AND paused.sequence < resumed.sequence
                     )
               )"#,
        )
        .bind(workflow_id)
        .bind(workflow_id)
        .bind(created_at)
        .fetch_one(&self.pool)
        .await?
            != 0)
    }

    pub async fn append_event(
        &self,
        event_id: &str,
        workflow_id: &str,
        event_type: &str,
        payload: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let sequence: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(sequence), 0) + 1 FROM workflow_events WHERE workflow_id = ?",
        )
        .bind(workflow_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO workflow_events
               (event_id, workflow_id, sequence, event_type, payload)
               VALUES (?, ?, ?, ?, ?)"#,
        )
        .bind(event_id)
        .bind(workflow_id)
        .bind(sequence)
        .bind(event_type)
        .bind(payload)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.reports_changed.notify_one();
        Ok(())
    }

    pub async fn list_events(&self, workflow_id: &str) -> Result<Vec<WorkflowEventRow>> {
        Ok(sqlx::query_as::<_, WorkflowEventRow>(
            r#"SELECT event_id, workflow_id, sequence, event_type, payload, created_at
               FROM workflow_events WHERE workflow_id = ? ORDER BY sequence"#,
        )
        .bind(workflow_id)
        .fetch_all(&self.pool)
        .await?)
    }
}
