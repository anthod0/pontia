use crate::{
    CreateSchedule, RunReference, ScheduleRow, ScheduleRunRow, UpdateSchedule, utc_millis,
};
use jiff::Timestamp;
use pontia_core::{Error, Result};
use sqlx::SqlitePool;
use uuid::Uuid;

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
        sqlx::query(
            "INSERT INTO schedules
                (schedule_id, cron_expr, profile_id, workspace_id, prompt,
                 delivery_target_kind, delivery_target_id, enabled, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?9, ?9)",
        )
        .bind(&id)
        .bind(&request.cron_expr)
        .bind(&request.profile_id)
        .bind(&request.workspace_id)
        .bind(&request.prompt)
        .bind(request.delivery_target_kind)
        .bind(&request.delivery_target_id)
        .bind(!request.disabled)
        .bind(utc_millis(Timestamp::now()))
        .execute(&self.pool)
        .await?;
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
        let result = sqlx::query(
            "UPDATE schedules
             SET cron_expr = coalesce(?, cron_expr), profile_id = coalesce(?, profile_id),
                 workspace_id = coalesce(?, workspace_id), prompt = coalesce(?, prompt),
                 updated_at = ?
             WHERE schedule_id = ?",
        )
        .bind(&patch.cron_expr)
        .bind(&patch.profile_id)
        .bind(&patch.workspace_id)
        .bind(&patch.prompt)
        .bind(utc_millis(Timestamp::now()))
        .bind(id)
        .execute(&self.pool)
        .await?;
        require_row(id, result)
    }

    pub(crate) async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let result =
            sqlx::query("UPDATE schedules SET enabled = ?, updated_at = ? WHERE schedule_id = ?")
                .bind(enabled)
                .bind(utc_millis(Timestamp::now()))
                .bind(id)
                .execute(&self.pool)
                .await?;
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
        let slot = utc_millis(reference.scheduled_for());
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO schedule_runs (run_id, schedule_id, session_id, scheduled_for, created_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(schedule_id, scheduled_for) DO NOTHING",
        )
        .bind(format!("run_{}", Uuid::now_v7()))
        .bind(reference.schedule_id())
        .bind(session_id)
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
