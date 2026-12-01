use pontia_agent_control::queries::TimePage;
use pontia_core::delivery::DeliveryTarget;
use pontia_core::{Error, Result};

use crate::models::{WorkflowNodeRow, WorkflowRow};

use super::WorkflowState;

#[derive(sqlx::FromRow)]
pub(crate) struct WorkflowNodeExecutionDetails {
    pub client_type: Option<String>,
    pub client_key: Option<String>,
    pub model: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct TargetWorkflowTimelineRow {
    pub workflow_id: String,
    pub title: String,
    pub created_at: String,
    pub timeline_ms: i64,
}

impl WorkflowState {
    pub(crate) async fn target_workflow_timeline_page(
        &self,
        target: &DeliveryTarget,
        page: TimePage<'_>,
        limit: u32,
    ) -> Result<Vec<TargetWorkflowTimelineRow>> {
        let (kind, application, id) = super::target_columns(target);
        let mut query = sqlx::QueryBuilder::new(
            r#"SELECT workflow_id, title, created_at,
                unixepoch(substr(created_at, 1, 19) ||
                    CASE WHEN substr(created_at, -1) = 'Z' THEN 'Z' ELSE substr(created_at, -6) END) * 1000
                + CASE WHEN substr(created_at, 20, 1) = '.' THEN
                    CAST(substr(substr(created_at, 21, length(created_at) - 20 -
                        CASE WHEN substr(created_at, -1) = 'Z' THEN 1 ELSE 6 END) || '000', 1, 3) AS INTEGER)
                  ELSE 0 END AS timeline_ms
               FROM workflows
               WHERE target_kind="#,
        );
        query
            .push_bind(kind)
            .push(" AND target_application_id IS ")
            .push_bind(application)
            .push(" AND target_id=")
            .push_bind(id);
        if let TimePage::Before(ms, workflow_id) | TimePage::After(ms, workflow_id) = page {
            query.push(if matches!(page, TimePage::After(..)) {
                " AND (timeline_ms, workflow_id) > ("
            } else {
                " AND (timeline_ms, workflow_id) < ("
            });
            query
                .push_bind(ms)
                .push(", ")
                .push_bind(workflow_id)
                .push(")");
        }
        query
            .push(if matches!(page, TimePage::After(..)) {
                " ORDER BY timeline_ms, workflow_id LIMIT "
            } else {
                " ORDER BY timeline_ms DESC, workflow_id DESC LIMIT "
            })
            .push_bind(limit);
        Ok(query.build_query_as().fetch_all(&self.pool).await?)
    }

    pub(crate) async fn target_workflow_timeline_entry(
        &self,
        target: &DeliveryTarget,
        workflow_id: &str,
    ) -> Result<Option<TargetWorkflowTimelineRow>> {
        let (kind, application, id) = super::target_columns(target);
        Ok(sqlx::query_as(
            r#"SELECT workflow_id, title, created_at,
                unixepoch(substr(created_at, 1, 19) ||
                    CASE WHEN substr(created_at, -1) = 'Z' THEN 'Z' ELSE substr(created_at, -6) END) * 1000
                + CASE WHEN substr(created_at, 20, 1) = '.' THEN
                    CAST(substr(substr(created_at, 21, length(created_at) - 20 -
                        CASE WHEN substr(created_at, -1) = 'Z' THEN 1 ELSE 6 END) || '000', 1, 3) AS INTEGER)
                  ELSE 0 END AS timeline_ms
               FROM workflows
               WHERE workflow_id=? AND target_kind=? AND target_application_id IS ? AND target_id=?"#,
        )
        .bind(workflow_id)
        .bind(kind)
        .bind(application)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub(crate) async fn session_has_related_workflows(&self, session_id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            r#"SELECT EXISTS(
                   SELECT 1 FROM workflows WHERE initiator_session_id = ?
                   UNION ALL
                   SELECT 1 FROM workflow_nodes WHERE session_id = ?
               )"#,
        )
        .bind(session_id)
        .bind(session_id)
        .fetch_one(&self.pool)
        .await?)
    }

    pub(crate) async fn interrupted_before_resume(
        &self,
        workflow_id: &str,
        interrupted_at: &str,
    ) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT state != 'running' OR (started_at IS NOT updated_at
                AND substr(?, 1, 23) <= substr(updated_at, 1, 23))
             FROM workflows WHERE workflow_id = ?",
        )
        .bind(interrupted_at)
        .bind(workflow_id)
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn has_delivery_target(
        &self,
        workflow_id: &str,
        target: &DeliveryTarget,
    ) -> Result<bool> {
        let (kind, application, id) = super::target_columns(target);
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflows WHERE workflow_id=? AND target_kind=? AND target_application_id IS ? AND target_id=?)")
            .bind(workflow_id).bind(kind).bind(application).bind(id).fetch_one(&self.pool).await?)
    }

    pub async fn delivery_target(&self, workflow_id: &str) -> Result<Option<DeliveryTarget>> {
        let target: Option<(String, Option<String>, String)> = sqlx::query_as(
            "SELECT target_kind, target_application_id, target_id FROM workflows WHERE workflow_id=?",
        )
        .bind(workflow_id)
        .fetch_optional(&self.pool)
        .await?;
        target
            .map(
                |(kind, application, id)| match (kind.as_str(), application) {
                    ("session", None) => Ok(DeliveryTarget::Session { session_id: id }),
                    ("application", Some(application_id)) => Ok(DeliveryTarget::Application {
                        application_id,
                        target_id: id,
                    }),
                    _ => Err(Error::Domain(format!(
                        "invalid Workflow delivery target {kind}"
                    ))),
                },
            )
            .transpose()
    }

    pub(crate) async fn list_workflows(
        &self,
        limit: u32,
        target: Option<&DeliveryTarget>,
        initiator_session_id: Option<&str>,
    ) -> Result<Vec<WorkflowRow>> {
        let columns = target.map(super::target_columns);
        Ok(sqlx::query_as::<_, WorkflowRow>(
            r#"SELECT workflow_id, title, cwd, state, initiator_session_id, failure_message, created_at,
                      updated_at, started_at, completed_at, cancelled_at, definition_revision
               FROM workflows
               WHERE (?1 IS NULL OR (target_kind=?1 AND target_application_id IS ?2 AND target_id=?3))
                 AND (?4 IS NULL OR initiator_session_id=?4)
               ORDER BY created_at DESC, workflow_id DESC
               LIMIT ?5"#,
        )
        .bind(columns.map(|c| c.0))
        .bind(columns.and_then(|c| c.1))
        .bind(columns.map(|c| c.2))
        .bind(initiator_session_id)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn list_active_workflows(
        &self,
        target: &DeliveryTarget,
    ) -> Result<Vec<WorkflowRow>> {
        let (kind, application, id) = super::target_columns(target);
        Ok(sqlx::query_as::<_, WorkflowRow>(
            r#"SELECT workflow_id, title, cwd, state, initiator_session_id, failure_message, created_at,
                      updated_at, started_at, completed_at, cancelled_at, definition_revision
               FROM workflows
               WHERE target_kind=?1 AND target_application_id IS ?2 AND target_id=?3
                 AND state='running'
               ORDER BY updated_at DESC, workflow_id DESC"#,
        )
        .bind(kind)
        .bind(application)
        .bind(id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn list_unfinished_workflows(
        &self,
        limit: u32,
        target: &DeliveryTarget,
        initiator_session_ids: &[String],
    ) -> Result<Vec<WorkflowRow>> {
        let (kind, application, id) = super::target_columns(target);
        Ok(sqlx::query_as::<_, WorkflowRow>(
            r#"SELECT workflow_id, title, cwd, state, initiator_session_id, failure_message, created_at,
                      updated_at, started_at, completed_at, cancelled_at, definition_revision
               FROM workflows
               WHERE ((target_kind=?1 AND target_application_id IS ?2 AND target_id=?3)
                      OR initiator_session_id IN (SELECT value FROM json_each(?4)))
                 AND state NOT IN ('completed','failed','cancelled')
               ORDER BY created_at DESC, workflow_id DESC
               LIMIT ?5"#,
        )
        .bind(kind)
        .bind(application)
        .bind(id)
        .bind(serde_json::to_string(initiator_session_ids)?)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn list_workflows_requiring_convergence(&self) -> Result<Vec<WorkflowRow>> {
        Ok(sqlx::query_as::<_, WorkflowRow>(
            r#"SELECT workflow_id, title, cwd, state, initiator_session_id, failure_message, created_at,
                      updated_at, started_at, completed_at, cancelled_at, definition_revision
               FROM workflows
               WHERE state = 'running'
               ORDER BY created_at, workflow_id"#,
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn get_workflow(&self, workflow_id: &str) -> Result<Option<WorkflowRow>> {
        Ok(sqlx::query_as::<_, WorkflowRow>(
            r#"SELECT workflow_id, title, cwd, state, initiator_session_id, failure_message, created_at,
                      updated_at, started_at, completed_at, cancelled_at, definition_revision
               FROM workflows WHERE workflow_id = ?"#,
        )
        .bind(workflow_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn list_nodes(&self, workflow_id: &str) -> Result<Vec<WorkflowNodeRow>> {
        Ok(sqlx::query_as::<_, WorkflowNodeRow>(
            r#"SELECT node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions,
                      final_reply, blocked_reason, activating, failure_message, execution_profile_id,
                      session_id, completed_at,
                      created_at
               FROM workflow_nodes WHERE workflow_id = ? ORDER BY step_index"#,
        )
        .bind(workflow_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn get_node(&self, node_id: &str) -> Result<Option<WorkflowNodeRow>> {
        Ok(sqlx::query_as::<_, WorkflowNodeRow>(
            r#"SELECT node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions,
                      final_reply, blocked_reason, activating, failure_message, execution_profile_id,
                      session_id, completed_at,
                      created_at
               FROM workflow_nodes WHERE node_id = ?"#,
        )
        .bind(node_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn get_node_by_session(&self, session_id: &str) -> Result<Option<WorkflowNodeRow>> {
        let nodes = sqlx::query_as::<_, WorkflowNodeRow>(
            r#"SELECT node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions,
                      final_reply, blocked_reason, activating, failure_message, execution_profile_id,
                      session_id, completed_at,
                      created_at
               FROM workflow_nodes WHERE session_id = ?
               ORDER BY created_at, node_id
               LIMIT 2"#,
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await?;
        match nodes.as_slice() {
            [] => Ok(None),
            [node] => Ok(Some(node.clone())),
            _ => Err(Error::StateConflict(format!(
                "session {session_id} is bound to multiple workflow nodes"
            ))),
        }
    }

    pub(crate) async fn node_execution_details(
        &self,
        node_id: &str,
    ) -> Result<WorkflowNodeExecutionDetails> {
        Ok(sqlx::query_as(
            r#"SELECT session.client_type,
                      CASE WHEN session.client_type = 'acp'
                           THEN json_extract(session.metadata, '$.acp_agent_id') END AS client_key,
                      json_extract(session.metadata, '$.model') AS model
               FROM workflow_nodes node
               LEFT JOIN sessions session ON session.session_id = node.session_id
               WHERE node.node_id = ?"#,
        )
        .bind(node_id)
        .fetch_one(&self.pool)
        .await?)
    }
}
