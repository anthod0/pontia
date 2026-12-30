use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use super::{MessageKind, MessageService, topics};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadAttachment {
    pub thread: String,
    pub message_ids: Vec<String>,
}

pub fn validate_message_id(value: &str) -> std::result::Result<(), &'static str> {
    if let Some(id) = value.strip_prefix("bmsg_")
        && let Ok(uuid) = uuid::Uuid::parse_str(id)
        && uuid.get_version_num() == 7
        && uuid.get_variant() == uuid::Variant::RFC4122
        && uuid.to_string() == id
    {
        Ok(())
    } else {
        Err("expected a bmsg_ message ID")
    }
}

fn check_id(id: &str) -> Result<()> {
    validate_message_id(id).map_err(|message| Error::Domain(message.into()))
}

const IN_SCOPE: &str = "bot_id=? AND id=? AND (SELECT topic_id FROM bot_topic_messages
    WHERE message_id=m.id AND membership='reply' LIMIT 1) IS ?";

pub(super) async fn thread_for_target(
    conn: &mut SqliteConnection,
    bot: &str,
    topic: Option<&str>,
    target: &str,
) -> Result<Option<String>> {
    check_id(target)?;
    let existing: Option<Option<String>> = sqlx::query_scalar(&format!(
        "SELECT thread_id FROM bot_messages m WHERE {IN_SCOPE}"
    ))
    .bind(bot)
    .bind(target)
    .bind(topic)
    .fetch_optional(&mut *conn)
    .await?;
    match existing {
        None => Ok(None),
        Some(Some(key)) => Ok(Some(key)),
        Some(None) => {
            let key = format!("bthr_{}", uuid::Uuid::now_v7());
            sqlx::query("UPDATE bot_messages SET thread_id=? WHERE id=?")
                .bind(&key)
                .bind(target)
                .execute(conn)
                .await?;
            Ok(Some(key))
        }
    }
}

pub(super) async fn attach_user_messages_in_tx(
    conn: &mut SqliteConnection,
    bot: &str,
    topic: Option<&str>,
    target: &str,
    users: &[String],
) -> Result<String> {
    let key = thread_for_target(conn, bot, topic, target)
        .await?
        .ok_or_else(|| {
            let scope = if topic.is_some() {
                "a reply in this topic"
            } else {
                "a main chat message"
            };
            Error::Domain(format!(
                "Use {scope} as the thread target or send independently with --no-thread"
            ))
        })?;
    for id in users {
        check_id(id)?;
        let (kind, content, current): (MessageKind, String, Option<String>) = sqlx::query_as(
            &format!("SELECT kind,content,thread_id FROM bot_messages m WHERE {IN_SCOPE}"),
        )
        .bind(bot)
        .bind(id)
        .bind(topic)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| Error::Domain(format!("Message {id} is outside this conversation")))?;
        if kind != MessageKind::UserInput || crate::quote::user_input(&content).1.is_some() {
            return Err(Error::Domain(format!(
                "Message {id} must be an unquoted user message"
            )));
        }
        if let Some(current) = current {
            if current != key {
                return Err(Error::Domain(format!(
                    "Message {id} already belongs to another thread. Reply to it separately with --thread {id}"
                )));
            }
            continue;
        }
        sqlx::query("UPDATE bot_messages SET thread_id=? WHERE id=?")
            .bind(&key)
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(key)
}

impl MessageService {
    pub(crate) async fn attach_to_thread(
        &self,
        bot: &str,
        topic: Option<&str>,
        session: &str,
        input: &ThreadAttachment,
    ) -> Result<()> {
        if !input.message_ids.iter().any(|id| id != &input.thread) {
            return Err(Error::Domain(
                "Attach at least one user message distinct from the target".into(),
            ));
        }
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(topic) = topic {
            if !topics::is_active_session(&mut *tx, bot, topic, session).await? {
                return Err(topics::topic_session_required());
            }
        } else if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE bot_id=? AND current_session_id=?)",
        )
        .bind(bot)
        .bind(session)
        .fetch_one(&mut *tx)
        .await?
        {
            return Err(Error::Conflict {
                code: "bot_session_required",
                message: crate::identity::IdentityError.to_string(),
            });
        }
        attach_user_messages_in_tx(&mut tx, bot, topic, &input.thread, &input.message_ids).await?;
        tx.commit().await?;
        Ok(())
    }
}
