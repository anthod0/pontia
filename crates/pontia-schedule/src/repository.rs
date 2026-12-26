use crate::{
    CreateSchedule, RunReference, ScheduleRow, ScheduleRunRow, UpdateSchedule, utc_millis,
};
use jiff::Timestamp;
use pontia_core::{Error, Result};
use sqlx::SqlitePool;
use uuid::Uuid;

pub(crate) enum RunOutcome<'a> {
    Session(&'a str),
    Workflow(&'a str),
    Overlap,
}

#[derive(Clone)]
pub struct ScheduleRepository {
    pool: SqlitePool,
}

impl ScheduleRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub(crate) async fn create(&self, request: &CreateSchedule) -> Result<String> {
        let id = format!("sch_{}", Uuid::now_v7());
        let result = sqlx::query(
            "INSERT INTO schedules
                (schedule_id, cron_expr, profile_id, workspace_id, prompt,
                 kind, overlap_policy, workflow_spec, delivery_target_kind, delivery_target_id, delivery_topic_id, enabled, created_at, updated_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13
             WHERE (?9 != 'bot' OR NOT EXISTS (SELECT 1 FROM bots WHERE bot_id=?10 AND archived_at IS NOT NULL))
             AND (?11 IS NULL OR EXISTS (SELECT 1 FROM bot_topics WHERE id=?11 AND bot_id=?10 AND status='open'))",
        )
        .bind(&id)
        .bind(&request.cron_expr)
        .bind(&request.profile_id)
        .bind(&request.workspace_id)
        .bind(&request.prompt)
        .bind(request.kind)
        .bind(request.overlap_policy.unwrap_or_else(|| request.kind.default_policy()))
        .bind(request.workflow_spec.as_ref().map(sqlx::types::Json))
        .bind(request.delivery_target_kind)
        .bind(&request.delivery_target_id)
        .bind(&request.delivery_topic_id)
        .bind(!request.disabled)
        .bind(utc_millis(Timestamp::now()))
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Err(topic_unavailable());
        }
        Ok(id)
    }

    pub(crate) async fn get(&self, id: &str) -> Result<ScheduleRow> {
        sqlx::query_as("SELECT * FROM schedules WHERE schedule_id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| missing(id))
    }

    pub(crate) async fn list(&self) -> Result<Vec<ScheduleRow>> {
        Ok(
            sqlx::query_as("SELECT * FROM schedules ORDER BY created_at DESC, schedule_id DESC")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    pub(crate) async fn enabled(&self) -> Result<Vec<ScheduleRow>> {
        Ok(sqlx::query_as("SELECT * FROM schedules WHERE enabled = 1")
            .fetch_all(&self.pool)
            .await?)
    }

    pub(crate) async fn update(&self, id: &str, patch: &UpdateSchedule) -> Result<()> {
        let destination = patch.destination.as_ref();
        let result = sqlx::query(
            "UPDATE schedules
             SET cron_expr = coalesce(?, cron_expr), profile_id = coalesce(?, profile_id),
                 workspace_id = coalesce(?, workspace_id), prompt = coalesce(?, prompt),
                 overlap_policy = coalesce(?, overlap_policy), workflow_spec = coalesce(?, workflow_spec), updated_at = ?,
                 delivery_target_id = coalesce(?9, delivery_target_id),
                 delivery_topic_id = CASE WHEN ?9 IS NULL THEN delivery_topic_id ELSE ?10 END
             WHERE schedule_id = ?8 AND (?9 IS NULL OR (
                 delivery_target_kind = 'bot' AND EXISTS (SELECT 1 FROM bots WHERE bot_id = ?9 AND archived_at IS NULL)
                 AND (?10 IS NULL OR EXISTS (SELECT 1 FROM bot_topics WHERE bot_id = ?9 AND id = ?10 AND status = 'open'))
             ))",
        )
        .bind(&patch.cron_expr)
        .bind(&patch.profile_id)
        .bind(&patch.workspace_id)
        .bind(&patch.prompt)
        .bind(patch.overlap_policy)
        .bind(patch.workflow_spec.as_ref().map(sqlx::types::Json))
        .bind(utc_millis(Timestamp::now()))
        .bind(id)
        .bind(destination.map(|d| &d.bot_id))
        .bind(destination.and_then(|d| d.topic_id.as_ref()))
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 && destination.is_some() {
            self.get(id).await?;
            return Err(Error::Domain("Transfer requires a Bot schedule, an active Bot and, if selected, an open Topic belonging to that Bot".into()));
        }
        require_row(id, result)
    }

    pub(crate) async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let result = sqlx::query(
            "UPDATE schedules SET enabled = ?1, updated_at = ?2 WHERE schedule_id = ?3
                AND (NOT ?1 OR delivery_target_kind != 'bot' OR NOT EXISTS (
                    SELECT 1 FROM bots WHERE bot_id=delivery_target_id AND archived_at IS NOT NULL))
                AND (NOT ?1 OR delivery_topic_id IS NULL OR EXISTS (SELECT 1 FROM bot_topics
                   WHERE id=delivery_topic_id AND bot_id=delivery_target_id AND status='open'))",
        )
        .bind(enabled)
        .bind(utc_millis(Timestamp::now()))
        .bind(id)
        .execute(&self.pool)
        .await?;
        if enabled && result.rows_affected() == 0 {
            self.get(id).await?;
            return Err(topic_unavailable());
        }
        require_row(id, result)
    }

    pub(crate) async fn delete(&self, id: &str) -> Result<()> {
        let result = sqlx::query("DELETE FROM schedules WHERE schedule_id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        require_row(id, result)
    }

    pub(crate) async fn run(&self, reference: &RunReference) -> Result<Option<ScheduleRunRow>> {
        Ok(sqlx::query_as(
            "SELECT * FROM schedule_runs WHERE schedule_id = ? AND scheduled_for = ?",
        )
        .bind(reference.schedule_id())
        .bind(utc_millis(reference.scheduled_for()))
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn record_run(
        &self,
        reference: &RunReference,
        session_id: &str,
    ) -> Result<ScheduleRunRow> {
        self.record_outcome(reference, RunOutcome::Session(session_id))
            .await
    }

    pub(crate) async fn record_outcome(
        &self,
        reference: &RunReference,
        outcome: RunOutcome<'_>,
    ) -> Result<ScheduleRunRow> {
        let (session_id, workflow_id, skip_reason) = match outcome {
            RunOutcome::Session(id) => (Some(id), None, None),
            RunOutcome::Workflow(id) => (None, Some(id), None),
            RunOutcome::Overlap => (None, None, Some("overlap_active")),
        };
        let slot = utc_millis(reference.scheduled_for());
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO schedule_runs (run_id, schedule_id, session_id, workflow_id, skip_reason, scheduled_for, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(schedule_id, scheduled_for) DO UPDATE SET
                 session_id=excluded.session_id, workflow_id=excluded.workflow_id, skip_reason=NULL
             WHERE schedule_runs.skip_reason IS NOT NULL AND excluded.skip_reason IS NULL",
        )
        .bind(format!("run_{}", Uuid::now_v7()))
        .bind(reference.schedule_id())
        .bind(session_id)
        .bind(workflow_id)
        .bind(skip_reason)
        .bind(&slot)
        .bind(utc_millis(Timestamp::now()))
        .execute(&mut *tx)
        .await?;
        let winner = sqlx::query_as(
            "SELECT * FROM schedule_runs WHERE schedule_id = ? AND scheduled_for = ?",
        )
        .bind(reference.schedule_id())
        .bind(slot)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(winner)
    }

    pub(crate) async fn session_runs(&self, id: &str) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT session_id FROM schedule_runs WHERE schedule_id=? AND session_id IS NOT NULL",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn runs(&self, id: &str, limit: u32) -> Result<Vec<ScheduleRunRow>> {
        Ok(sqlx::query_as(
            "SELECT * FROM schedule_runs WHERE schedule_id = ? ORDER BY scheduled_for DESC LIMIT ?",
        )
        .bind(id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }
}

pub(crate) fn topic_unavailable() -> Error {
    Error::StateConflict(
        "Schedule delivery requires an active Bot and, if selected, an open Topic belonging to that Bot".into(),
    )
}

fn missing(id: &str) -> Error {
    Error::NotFound(format!("schedule {id}"))
}

fn require_row(id: &str, result: sqlx::sqlite::SqliteQueryResult) -> Result<()> {
    if result.rows_affected() == 0 {
        Err(missing(id))
    } else {
        Ok(())
    }
}
