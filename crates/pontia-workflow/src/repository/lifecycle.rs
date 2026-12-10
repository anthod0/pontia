use pontia_core::{Error, Result, domain::FailureInfo};

use super::{CancelWorkflowRecordOutcome, WorkflowState};

impl WorkflowState {
    pub(crate) async fn fail_pending(&self, workflow_id: &str, reason: &str) -> Result<()> {
        let failure = FailureInfo::from_message(reason);
        let result = sqlx::query(
            "UPDATE workflows SET state='failed', failure_message=?, failure=?, report_revision=report_revision+1,
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE workflow_id=? AND state='pending'",
        )
        .bind(&failure.summary)
        .bind(sqlx::types::Json(&failure))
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
        self.suspend_with_targets(workflow_id, None).await
    }

    pub(crate) async fn suspend_with_targets(
        &self,
        workflow_id: &str,
        blocked_node: Option<&str>,
    ) -> Result<Vec<(String, Option<String>)>> {
        let state = if blocked_node.is_some() {
            "blocked"
        } else {
            "paused"
        };
        let targets = self.turn_targets(workflow_id, false).await?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let changed = sqlx::query(
            "UPDATE workflows SET state=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),
             report_revision=report_revision+(?2 IS NOT NULL)
             WHERE workflow_id=?3 AND state='running'
             AND NOT EXISTS (SELECT 1 FROM workflow_nodes WHERE workflow_id=?3 AND activating=1)
             AND (?2 IS NULL OR EXISTS (SELECT 1 FROM workflow_nodes WHERE workflow_id=?3
                 AND node_id=?2 AND blocked_reason IS NOT NULL AND completed_at IS NULL))",
        )
        .bind(state)
        .bind(blocked_node)
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} cannot enter {state}"
            )));
        }
        let targets = Self::record_pause_turns(&mut tx, workflow_id, targets).await?;
        tx.commit().await?;
        if blocked_node.is_some() {
            self.reports_changed.notify_one();
        }
        self.notify_changed(workflow_id);
        Ok(targets)
    }

    pub async fn resume_workflow(&self, workflow_id: &str) -> Result<()> {
        let workflow = self
            .get_workflow(workflow_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("workflow {workflow_id} not found")))?;
        self.resume_with_targets(workflow_id, &workflow.state, None)
            .await
            .map(|_| ())
    }

    pub(crate) async fn resume_with_targets(
        &self,
        workflow_id: &str,
        source: &str,
        answered_node: Option<(&str, &str)>,
    ) -> Result<Vec<(String, Option<String>)>> {
        let mut targets = if source == "paused" {
            self.turn_targets(workflow_id, true).await?
        } else {
            Vec::new()
        };
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some((node_id, session_id)) = answered_node {
            let cleared = sqlx::query(
                "UPDATE workflow_nodes SET blocked_reason=NULL WHERE workflow_id=?1 AND node_id=?2
                 AND session_id=?3 AND completed_at IS NULL AND failure_message IS NULL AND blocked_reason IS NOT NULL
                 AND EXISTS (SELECT 1 FROM workflows WHERE workflow_id=?1 AND state='blocked')",
            )
            .bind(workflow_id)
            .bind(node_id)
            .bind(session_id)
            .execute(&mut *tx)
            .await?;
            if cleared.rows_affected() != 1 {
                return Err(Error::StateConflict(format!(
                    "workflow node {node_id} is no longer blocked"
                )));
            }
        }
        let changed = sqlx::query(
            "UPDATE workflows SET state='running', updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE workflow_id=?1 AND state=?2 AND state IN ('paused','blocked')
             AND NOT EXISTS (SELECT 1 FROM workflow_nodes WHERE workflow_id=?1
                 AND (activating=1 OR (workflows.state='blocked' AND blocked_reason IS NOT NULL)))",
        )
        .bind(workflow_id)
        .bind(source)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            if answered_node.is_none() {
                return Err(Error::StateConflict(format!(
                    "workflow {workflow_id} must be paused or blocked with all blockers resolved and no activation in progress"
                )));
            }
            tx.commit().await?;
            self.notify_changed(workflow_id);
            return Ok(Vec::new());
        }
        if source == "blocked" {
            targets = sqlx::query_as(
                "SELECT session_id, pause_turn_id FROM workflow_nodes
                WHERE workflow_id=? AND session_id IS NOT NULL AND pause_turn_id IS NOT NULL
                AND completed_at IS NULL AND failure_message IS NULL ORDER BY step_index",
            )
            .bind(workflow_id)
            .fetch_all(&mut *tx)
            .await?;
        } else {
            targets = Self::record_pause_turns(&mut tx, workflow_id, targets).await?;
        }
        tx.commit().await?;
        self.notify_changed(workflow_id);
        Ok(targets)
    }

    async fn record_pause_turns(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        workflow_id: &str,
        targets: Vec<(String, Option<String>)>,
    ) -> Result<Vec<(String, Option<String>)>> {
        let mut recorded = Vec::with_capacity(targets.len());
        for (session_id, turn_id) in targets {
            let changed = sqlx::query("UPDATE workflow_nodes SET pause_turn_id=? WHERE workflow_id=? AND session_id=?
                         AND completed_at IS NULL AND failure_message IS NULL AND blocked_reason IS NULL")
                .bind(&turn_id)
                .bind(workflow_id)
                .bind(&session_id)
                .execute(&mut **tx)
                .await?;
            if changed.rows_affected() == 1 {
                recorded.push((session_id, turn_id));
            }
        }
        Ok(recorded)
    }

    async fn turn_targets(
        &self,
        workflow_id: &str,
        resuming: bool,
    ) -> Result<Vec<(String, Option<String>)>> {
        let mut targets = Vec::new();
        for session_id in self.active_session_ids(workflow_id).await? {
            let Some(session) = self.queries.session_snapshot(&session_id).await? else {
                continue;
            };
            let turn_id = match (resuming, session.state.as_str()) {
                (false, "busy" | "waiting_for_interaction") => session
                    .turns
                    .iter()
                    .find(|turn| matches!(turn.state.as_str(), "queued" | "running"))
                    .map(|turn| turn.turn_id.clone()),
                (true, "interrupted") => {
                    crate::models::interrupted_turn(&session).map(str::to_owned)
                }
                _ => continue,
            };
            if turn_id.is_some() || session.state == "waiting_for_interaction" {
                targets.push((session_id, turn_id));
            }
        }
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
        self.suspend_with_targets(workflow_id, Some(node_id))
            .await
            .map(|_| ())
    }

    pub async fn fail_unfinished_workflow_node(
        &self,
        workflow_id: &str,
        node_id: &str,
        failure: &FailureInfo,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "UPDATE workflow_nodes SET failure_message=?, failure=? WHERE node_id=? AND workflow_id=? AND completed_at IS NULL AND blocked_reason IS NULL",
        )
        .bind(&failure.summary)
        .bind(sqlx::types::Json(failure))
        .bind(node_id)
        .bind(workflow_id)
        .execute(&mut *tx)
        .await?;
        let result = sqlx::query(
            r#"UPDATE workflows
               SET state = 'failed',
                   failure_message = ?, failure = ?,
                   report_revision = report_revision + 1,
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
               WHERE workflow_id = ?
                 AND state = 'running'
                 AND EXISTS (
                     SELECT 1 FROM workflow_nodes
                     WHERE workflow_nodes.workflow_id = workflows.workflow_id
                       AND workflow_nodes.node_id = ?
                       AND workflow_nodes.completed_at IS NULL
                       AND workflow_nodes.blocked_reason IS NULL
                 )"#,
        )
        .bind(&failure.summary)
        .bind(sqlx::types::Json(failure))
        .bind(workflow_id)
        .bind(node_id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StateConflict(format!(
                "workflow {workflow_id} must exist in running state with unfinished node {node_id}"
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
