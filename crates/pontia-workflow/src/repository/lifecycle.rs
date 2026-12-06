use pontia_core::{Error, Result};

use super::{CancelWorkflowRecordOutcome, WorkflowState};

impl WorkflowState {
    pub(crate) async fn fail_pending(&self, workflow_id: &str, reason: &str) -> Result<()> {
        let result = sqlx::query(
            "UPDATE workflows SET state='failed', failure_message=?, report_revision=report_revision+1,
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE workflow_id=? AND state='pending'",
        )
        .bind(reason)
        .bind(workflow_id)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 1 {
            self.reports_changed.notify_one();
            self.notify_changed(workflow_id);
        }
        Ok(())
    }

    pub async fn start_workflow(&self, workflow_id: &str) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state = 'running',
                   started_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
               WHERE workflow_id = ? AND state = 'pending'"#,
        )
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} must exist in pending state"
            )));
        }
        sqlx::query(
            "UPDATE workflow_nodes SET activating=1 WHERE workflow_id=? AND depends_on='[]' AND session_id IS NULL",
        )
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.notify_changed(workflow_id);
        Ok(())
    }

    pub async fn pause_workflow(&self, workflow_id: &str) -> Result<()> {
        self.pause_with_targets(workflow_id).await.map(|_| ())
    }

    pub(crate) async fn pause_with_targets(
        &self,
        workflow_id: &str,
    ) -> Result<Vec<(String, Option<String>)>> {
        self.transition_workflow_state(workflow_id, "running", "paused")
            .await
    }

    pub async fn resume_workflow(&self, workflow_id: &str) -> Result<()> {
        self.resume_with_targets(workflow_id).await.map(|_| ())
    }

    pub(crate) async fn resume_with_targets(
        &self,
        workflow_id: &str,
    ) -> Result<Vec<(String, Option<String>)>> {
        self.transition_workflow_state(workflow_id, "paused", "running")
            .await
    }

    async fn transition_workflow_state(
        &self,
        workflow_id: &str,
        expected_state: &str,
        state: &str,
    ) -> Result<Vec<(String, Option<String>)>> {
        let mut targets = Vec::new();
        for session_id in self.active_session_ids(workflow_id).await? {
            let Some(session) = self.queries.session_snapshot(&session_id).await? else {
                continue;
            };
            let turn_id = match (state, session.state.as_str()) {
                ("paused", "busy" | "waiting_for_interaction") => session
                    .turns
                    .iter()
                    .find(|turn| matches!(turn.state.as_str(), "queued" | "running"))
                    .map(|turn| turn.turn_id.clone()),
                ("running", "interrupted") => {
                    crate::models::interrupted_turn(&session).map(str::to_owned)
                }
                _ => continue,
            };
            if turn_id.is_some() || session.state == "waiting_for_interaction" {
                targets.push((session_id, turn_id));
            }
        }
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state = ?, updated_at = ?
               WHERE workflow_id = ?
                 AND state = ?
                 AND NOT EXISTS (
                     SELECT 1 FROM workflow_nodes
                     WHERE workflow_nodes.workflow_id=workflows.workflow_id AND activating=1
                 )"#,
        )
        .bind(state)
        .bind(
            pontia_core::time::utc_now()
                .format(&time::format_description::well_known::Iso8601::DEFAULT)
                .expect("UTC timestamp"),
        )
        .bind(workflow_id)
        .bind(expected_state)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} must be {expected_state} without a node activation"
            )));
        }
        for (session_id, turn_id) in &targets {
            sqlx::query("UPDATE workflow_nodes SET pause_turn_id=? WHERE workflow_id=? AND session_id=?
                         AND completed_at IS NULL AND failure_message IS NULL AND blocked_reason IS NULL")
                .bind(turn_id)
                .bind(workflow_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.notify_changed(workflow_id);
        Ok(targets)
    }

    pub async fn complete_workflow(&self, workflow_id: &str) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state = 'completed',
                   completed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                   report_revision = report_revision + 1,
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
               WHERE workflow_id = ? AND state = 'running'"#,
        )
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} must exist in running state"
            )));
        }
        tx.commit().await?;
        self.reports_changed.notify_one();
        self.notify_changed(workflow_id);
        Ok(())
    }

    pub async fn finish_blocked_node(&self, workflow_id: &str, node_id: &str) -> Result<()> {
        self.transition_running_workflow(workflow_id, node_id, "blocked", None)
            .await
    }

    pub async fn fail_unfinished_workflow_node(
        &self,
        workflow_id: &str,
        node_id: &str,
        failure_message: &str,
    ) -> Result<()> {
        self.transition_running_workflow(workflow_id, node_id, "failed", Some(failure_message))
            .await
    }

    async fn transition_running_workflow(
        &self,
        workflow_id: &str,
        unfinished_node_id: &str,
        state: &str,
        failure_message: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "UPDATE workflow_nodes SET failure_message=? WHERE node_id=? AND workflow_id=? AND completed_at IS NULL AND ?='failed'",
        )
        .bind(failure_message)
        .bind(unfinished_node_id)
        .bind(workflow_id)
        .bind(state)
        .execute(&mut *tx)
        .await?;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state = ?,
                   failure_message = ?,
                   report_revision = report_revision + 1,
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
               WHERE workflow_id = ?
                 AND state = 'running'
                 AND EXISTS (
                     SELECT 1 FROM workflow_nodes
                     WHERE workflow_nodes.workflow_id = workflows.workflow_id
                       AND workflow_nodes.node_id = ?
                       AND workflow_nodes.completed_at IS NULL
                       AND (workflow_nodes.blocked_reason IS NOT NULL) = (? = 'blocked')
                 )"#,
        )
        .bind(state)
        .bind(failure_message)
        .bind(workflow_id)
        .bind(unfinished_node_id)
        .bind(state)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} must exist in running state with unfinished node {unfinished_node_id}"
            )));
        }
        tx.commit().await?;
        self.reports_changed.notify_one();
        self.notify_changed(workflow_id);
        Ok(())
    }

    pub async fn cancel_workflow(&self, workflow_id: &str) -> Result<CancelWorkflowRecordOutcome> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let current = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT state, cancelled_at FROM workflows WHERE workflow_id=?",
        )
        .bind(workflow_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::NotFound(format!("workflow {workflow_id} not found")))?;
        let session_ids = sqlx::query_scalar(
            "SELECT session_id FROM workflow_nodes WHERE workflow_id=? AND session_id IS NOT NULL ORDER BY step_index",
        )
        .bind(workflow_id)
        .fetch_all(&mut *tx)
        .await?;
        if current.0 == "cancelled" {
            let cancelled_at = current.1.ok_or_else(|| {
                Error::Domain(format!(
                    "workflow {workflow_id} is cancelled without a cancellation time"
                ))
            })?;
            tx.commit().await?;
            return Ok(CancelWorkflowRecordOutcome {
                session_ids,
                cancelled_at,
            });
        }
        if !matches!(current.0.as_str(), "pending" | "paused" | "blocked") {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} cannot be cancelled from {}",
                current.0
            )));
        }
        let cancelled_at = pontia_core::time::utc_now()
            .format(&time::format_description::well_known::Iso8601::DEFAULT)
            .expect("UTC timestamp");
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state='cancelled', cancelled_at=?, report_revision=report_revision+1, updated_at=?
               WHERE workflow_id=? AND state IN ('pending','paused','blocked')"#,
        )
        .bind(&cancelled_at)
        .bind(&cancelled_at)
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} changed while it was being cancelled"
            )));
        }
        tx.commit().await?;
        self.reports_changed.notify_one();
        self.notify_changed(workflow_id);
        Ok(CancelWorkflowRecordOutcome {
            session_ids,
            cancelled_at,
        })
    }
}
