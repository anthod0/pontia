use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use pontia_agent_control::{agent_clients::AgentClientService, clients::ClientRegistry};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::identity::IdentityError;

mod initialization;
mod instructions;

fn normalize_description(description: Option<&str>) -> Option<&str> {
    description.map(str::trim).filter(|text| !text.is_empty())
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum AvatarShape {
    #[default]
    Classic,
    Mochi,
    Cloud,
    Drop,
    Blob,
    Ghost,
    Onigiri,
    Egg,
    Pudding,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum AvatarColor {
    #[default]
    Blue,
    Aqua,
    Green,
    Yellow,
    Orange,
    Purple,
    Indigo,
    Brown,
    Rose,
}

#[derive(Clone, Debug, Deserialize, Serialize, sqlx::FromRow, PartialEq, Eq)]
pub struct Bot {
    pub bot_id: String,
    pub name: String,
    pub description: Option<String>,
    pub avatar_shape: AvatarShape,
    pub avatar_color: AvatarColor,
    pub client_type: String,
    pub client_key: String,
    pub model: String,
    pub reasoning_effort: Option<String>,
    pub archived_at: Option<String>,
    pub current_session_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip)]
    pub(crate) awaiting_reply: bool,
    #[serde(skip)]
    pub(crate) awaiting_reply_after: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BotIdleTimer {
    pub since: String,
    pub turn_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BotConfiguration {
    pub name: String,
    pub description: Option<String>,
    pub avatar_shape: Option<AvatarShape>,
    pub avatar_color: Option<AvatarColor>,
    pub client_type: String,
    pub client_key: String,
    pub model: String,
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct BotUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub clear_description: bool,
    pub avatar_shape: Option<AvatarShape>,
    pub avatar_color: Option<AvatarColor>,
    pub client_type: Option<String>,
    pub client_key: Option<String>,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub clear_reasoning_effort: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error(transparent)]
    Rejected(#[from] Error),
    #[error(
        "Bot {bot_id} was saved but initialization failed: {source}; retry initialize with this bot_id"
    )]
    Initialization {
        bot_id: String,
        #[source]
        source: Error,
    },
}

#[derive(Clone, Debug)]
pub enum BotRecordChange {
    Updated(String),
    Deleted(String),
}

#[derive(Clone)]
pub struct BotService {
    pool: SqlitePool,
    home: PathBuf,
    clients: AgentClientService,
    changes: tokio::sync::broadcast::Sender<BotRecordChange>,
    initialization_gate: Arc<tokio::sync::Mutex<()>>,
}

pub(crate) fn archived() -> Error {
    Error::Conflict {
        code: "bot_archived",
        message: "Unarchive this Bot first".into(),
    }
}

impl BotService {
    pub fn new(pool: SqlitePool, pontia_home: &Path, clients: ClientRegistry) -> Self {
        Self {
            clients: AgentClientService::new(pool.clone(), clients),
            pool,
            home: pontia_home.to_owned(),
            changes: tokio::sync::broadcast::channel(256).0,
            initialization_gate: Arc::default(),
        }
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<BotRecordChange> {
        self.changes.subscribe()
    }

    fn updated(&self, bot_id: &str) {
        let _ = self
            .changes
            .send(BotRecordChange::Updated(bot_id.to_owned()));
    }

    pub async fn create(
        &self,
        configuration: BotConfiguration,
    ) -> std::result::Result<Bot, CreateError> {
        self.validate(&configuration).await?;
        let bot: Bot = sqlx::query_as(
            "INSERT INTO bots (bot_id, name, description, avatar_shape, avatar_color, client_type, client_key, model, reasoning_effort)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(format!("bot_{}", uuid::Uuid::now_v7()))
        .bind(configuration.name.trim())
        .bind(normalize_description(configuration.description.as_deref()))
        .bind(configuration.avatar_shape.unwrap_or_default())
        .bind(configuration.avatar_color.unwrap_or_default())
        .bind(configuration.client_type)
        .bind(configuration.client_key)
        .bind(configuration.model)
        .bind(configuration.reasoning_effort)
        .fetch_one(&self.pool)
        .await
        .map_err(Error::from)?;
        self.updated(&bot.bot_id);
        self.initialize(&bot.bot_id)
            .await
            .map_err(|source| CreateError::Initialization {
                bot_id: bot.bot_id.clone(),
                source,
            })?;
        Ok(bot)
    }

    pub async fn get(&self, bot_id: &str) -> Result<Bot> {
        sqlx::query_as("SELECT * FROM bots WHERE bot_id = ?")
            .bind(bot_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Bot {bot_id} not found")))
    }

    pub(crate) async fn active(&self, bot_id: &str) -> Result<Bot> {
        let bot = self.get(bot_id).await?;
        if bot.archived_at.is_some() {
            return Err(archived());
        }
        Ok(bot)
    }

    pub async fn list(&self) -> Result<Vec<Bot>> {
        self.list_with_archived(false).await
    }

    pub async fn list_with_archived(&self, include_archived: bool) -> Result<Vec<Bot>> {
        Ok(sqlx::query_as(
            "SELECT * FROM bots WHERE archived_at IS NULL OR ?
                ORDER BY archived_at IS NOT NULL, archived_at DESC, created_at, bot_id",
        )
        .bind(include_archived)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn update(&self, bot_id: &str, configuration: BotConfiguration) -> Result<Bot> {
        let _guard = self.initialization_gate.lock().await;
        self.active(bot_id).await?;
        self.save_configuration(bot_id, configuration, None).await
    }

    pub(crate) async fn update_for_session(
        &self,
        bot_id: &str,
        session_id: &str,
        input: BotUpdate,
    ) -> Result<Bot> {
        if input == BotUpdate::default() {
            return Err(Error::Domain("Specify at least one Bot field".into()));
        }
        if input.clear_description && input.description.is_some() {
            return Err(Error::Domain(
                "Cannot set and clear description together".into(),
            ));
        }
        if input.clear_reasoning_effort && input.reasoning_effort.is_some() {
            return Err(Error::Domain(
                "Cannot set and clear reasoning_effort together".into(),
            ));
        }
        let _guard = self.initialization_gate.lock().await;
        let bot = self.active(bot_id).await?;
        let configuration = BotConfiguration {
            name: input.name.unwrap_or(bot.name),
            description: if input.clear_description {
                None
            } else {
                input.description.or(bot.description)
            },
            avatar_shape: input.avatar_shape,
            avatar_color: input.avatar_color,
            client_type: input.client_type.unwrap_or(bot.client_type),
            client_key: input.client_key.unwrap_or(bot.client_key),
            model: input.model.unwrap_or(bot.model),
            reasoning_effort: if input.clear_reasoning_effort {
                None
            } else {
                input.reasoning_effort.or(bot.reasoning_effort)
            },
        };
        self.save_configuration(bot_id, configuration, Some(session_id))
            .await
    }

    async fn save_configuration(
        &self,
        bot_id: &str,
        configuration: BotConfiguration,
        session_id: Option<&str>,
    ) -> Result<Bot> {
        self.validate(&configuration).await?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("UPDATE bot_topics SET config_changed=1 WHERE bot_id=?1 AND session_ref IS NOT NULL
            AND EXISTS(SELECT 1 FROM bots WHERE bot_id=?1 AND (client_type IS NOT ?2 OR client_key IS NOT ?3 OR model IS NOT ?4 OR reasoning_effort IS NOT ?5))")
            .bind(bot_id).bind(&configuration.client_type).bind(&configuration.client_key).bind(&configuration.model)
            .bind(&configuration.reasoning_effort).execute(&mut *tx).await?;
        let bot = sqlx::query_as(
            "UPDATE bots SET name = ?, description = ?, client_type = ?, client_key = ?, model = ?, reasoning_effort = ?,
             avatar_shape = COALESCE(?, avatar_shape), avatar_color = COALESCE(?, avatar_color),
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE bot_id = ? AND (? IS NULL OR current_session_id = ?) RETURNING *",
        )
        .bind(configuration.name.trim())
        .bind(normalize_description(configuration.description.as_deref()))
        .bind(configuration.client_type)
        .bind(configuration.client_key)
        .bind(configuration.model)
        .bind(configuration.reasoning_effort)
        .bind(configuration.avatar_shape)
        .bind(configuration.avatar_color)
        .bind(bot_id)
        .bind(session_id)
        .bind(session_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::Conflict {
            code: "bot_session_required",
            message: IdentityError.to_string(),
        })?;
        tx.commit().await?;
        self.updated(bot_id);
        Ok(bot)
    }

    pub(crate) async fn set_archived(
        &self,
        bot_id: &str,
        archive: bool,
        on_target_invalidated: Option<crate::conversation::TargetInvalidationHook>,
    ) -> Result<Bot> {
        let _guard = self.initialization_gate.lock().await;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let bot = sqlx::query_as(
            "UPDATE bots SET archived_at=CASE WHEN ? THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') END,
                updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), current_session_id=NULL,
                idle_since=NULL,idle_turn_id=NULL,awaiting_reply=0,awaiting_reply_after=NULL
             WHERE bot_id=? RETURNING *",
        )
        .bind(archive)
        .bind(bot_id)
        .fetch_one(&mut *tx)
        .await?;
        if archive {
            sqlx::query(
                "UPDATE bot_topics SET session_ref=NULL,config_changed=0,
                idle_since=NULL,idle_turn_id=NULL,awaiting_reply=0,awaiting_reply_after=NULL
                WHERE bot_id=?",
            )
            .bind(bot_id)
            .execute(&mut *tx)
            .await?;
            if let Some(invalidate) = on_target_invalidated {
                invalidate(&mut tx, bot_id, None).await?;
            }
        }
        tx.commit().await?;
        self.updated(bot_id);
        Ok(bot)
    }

    /// Deletes the Bot, its chat and associations, and its directory, all or nothing in the database.
    pub(crate) async fn delete(
        &self,
        bot_id: &str,
        on_target_invalidated: Option<crate::conversation::TargetInvalidationHook>,
    ) -> Result<()> {
        let _guard = self.initialization_gate.lock().await;
        let mut tx = self.pool.begin().await?;
        if let Some(invalidate) = on_target_invalidated {
            invalidate(&mut tx, bot_id, None).await?;
        }
        for table in [
            "bot_topics",
            "bot_messages",
            "bot_helpers",
            "bot_notifications",
            "bots",
        ] {
            sqlx::query(&format!("DELETE FROM {table} WHERE bot_id = ?"))
                .bind(bot_id)
                .execute(&mut *tx)
                .await?;
        }
        // Remove files before committing so a failure leaves the Bot in place to retry.
        match tokio::fs::remove_dir_all(self.home.join("bot").join(bot_id)).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        tx.commit().await?;
        let _ = self
            .changes
            .send(BotRecordChange::Deleted(bot_id.to_owned()));
        Ok(())
    }

    pub async fn directory(&self, bot_id: &str) -> Result<PathBuf> {
        let bot = self.get(bot_id).await?;
        Ok(self.home.join("bot").join(bot.bot_id))
    }

    /// Shared launch directory for Sessions that only read Bot data, such as retrieval and Dreaming.
    pub async fn read_only_directory(&self) -> Result<PathBuf> {
        let directory = self.home.join("bot").join("readonly");
        tokio::fs::create_dir_all(&directory).await?;
        Ok(directory)
    }

    /// The conversation service owns Session lifecycle and routing around this pointer.
    pub async fn set_current_session(&self, bot_id: &str, session_id: Option<&str>) -> Result<Bot> {
        sqlx::query_as(
            "UPDATE bots SET current_session_id = ?, idle_since = NULL, idle_turn_id = NULL, awaiting_reply_after = NULL,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE bot_id = ? RETURNING *",
        )
        .bind(session_id)
        .bind(bot_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Bot {bot_id} not found")))
    }

    pub(crate) async fn idle_timer(
        &self,
        bot_id: &str,
        topic: Option<&str>,
    ) -> Result<Option<BotIdleTimer>> {
        let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(if topic.is_some() {
            "SELECT idle_since,idle_turn_id FROM bot_topics WHERE id=?"
        } else {
            "SELECT idle_since, idle_turn_id FROM bots WHERE bot_id = ?"
        })
        .bind(topic.unwrap_or(bot_id))
        .fetch_optional(&self.pool)
        .await?;
        let Some((since, turn_id)) = row else {
            return Err(Error::NotFound(format!("Bot {bot_id} not found")));
        };
        Ok(since.map(|since| BotIdleTimer { since, turn_id }))
    }

    pub(crate) async fn idle_timers(&self) -> Result<Vec<(String, Option<String>, String)>> {
        Ok(sqlx::query_as("SELECT bot_id,NULL,idle_since FROM bots WHERE idle_since IS NOT NULL
            UNION ALL SELECT bot_id,id,idle_since FROM bot_topics WHERE idle_since IS NOT NULL AND status='open'")
            .fetch_all(&self.pool).await?)
    }

    pub(crate) async fn set_idle_timer(
        &self,
        bot_id: &str,
        topic: Option<&str>,
        since: &str,
        turn_id: Option<&str>,
    ) -> Result<()> {
        sqlx::query(if topic.is_some() {
            "UPDATE bot_topics SET idle_since=?,idle_turn_id=? WHERE id=?"
        } else {
            "UPDATE bots SET idle_since = ?, idle_turn_id = ? WHERE bot_id = ?"
        })
        .bind(since)
        .bind(turn_id)
        .bind(topic.unwrap_or(bot_id))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub(crate) async fn clear_idle_timer(&self, bot_id: &str, topic: Option<&str>) -> Result<()> {
        let query = if topic.is_some() {
            "UPDATE bot_topics SET idle_since=NULL,idle_turn_id=NULL WHERE id=? AND idle_since IS NOT NULL"
        } else {
            "UPDATE bots SET idle_since=NULL,idle_turn_id=NULL WHERE bot_id=? AND idle_since IS NOT NULL"
        };
        sqlx::query(query)
            .bind(topic.unwrap_or(bot_id))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn validate(&self, configuration: &BotConfiguration) -> Result<()> {
        for (field, value) in [
            ("name", &configuration.name),
            ("client_type", &configuration.client_type),
            ("client_key", &configuration.client_key),
            ("model", &configuration.model),
        ] {
            if value.trim().is_empty() {
                return Err(Error::Domain(format!("{field} cannot be empty")));
            }
        }
        if let Some(effort) = &configuration.reasoning_effort {
            return self
                .clients
                .validate_model_selection(
                    &configuration.client_type,
                    &configuration.client_key,
                    &configuration.model,
                    Some(effort),
                    &self.home,
                )
                .await;
        }
        self.clients
            .resolve(&configuration.client_type, &configuration.client_key)
            .await?;
        Ok(())
    }
}
