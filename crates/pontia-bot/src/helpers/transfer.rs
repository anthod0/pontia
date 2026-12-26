use super::{HelperService, forbidden};
use pontia_core::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferHelper {
    pub session_id: String,
    pub bot_id: Option<String>,
    pub topic_id: Option<String>,
    #[serde(default)]
    pub to_main: bool,
    pub note: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Handoff {
    title: String,
    description: String,
    workspace: String,
    state: String,
    initial_instruction: String,
    latest_instruction: String,
    latest_reply: String,
}

impl HelperService {
    pub(super) async fn transfer(
        &self,
        bot: &str,
        topic: Option<&str>,
        input: TransferHelper,
    ) -> Result<Value> {
        let pool = self.control.db();
        let target_topic = input.topic_id.as_deref();
        let target_bot = match (input.bot_id.as_deref(), target_topic, input.to_main) {
            (Some(id), None, false) => id.to_owned(),
            (None, None, true) => bot.to_owned(),
            (None, Some(id), false) => {
                sqlx::query_scalar("SELECT bot_id FROM bot_topics WHERE id=? AND status='open'")
                    .bind(id)
                    .fetch_optional(&pool)
                    .await?
                    .ok_or_else(|| Error::NotFound(format!("Open Topic {id} not found")))?
            }
            _ => {
                return Err(Error::Domain(
                    "Choose exactly one transfer destination".into(),
                ));
            }
        };
        if target_bot == bot && target_topic == topic {
            return Err(Error::Domain(
                "The destination is already the current conversation".into(),
            ));
        }

        let session = &input.session_id;
        let _guard = self.conversation.lifecycle.lock().await;
        let mut tx = pool.begin().await?;
        let update = sqlx::query(
            "UPDATE bot_helpers SET bot_id=?1, initiator_topic_id=?2
             WHERE session_id=?3 AND bot_id=?4 AND initiator_topic_id IS ?5
               AND reference GLOB 'helper:*' AND bot_close_requested_after_position IS NULL
               AND EXISTS (SELECT 1 FROM sessions WHERE session_id=?3 AND state IN ('busy','idle'))
               AND EXISTS (SELECT 1 FROM bots WHERE bot_id=?1 AND archived_at IS NULL)
               AND (?2 IS NULL OR EXISTS (SELECT 1 FROM bot_topics WHERE id=?2 AND bot_id=?1 AND status='open'))"
        )
        .bind(&target_bot)
        .bind(target_topic)
        .bind(session)
        .bind(bot)
        .bind(topic)
        .execute(&mut *tx)
        .await?;
        if update.rows_affected() == 0 {
            let owner: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT bot_id, initiator_topic_id FROM bot_helpers WHERE session_id=?",
            )
            .bind(session)
            .fetch_optional(&mut *tx)
            .await?;
            if !owner.is_some_and(|(id, t)| id == bot && t.as_deref() == topic) {
                return Err(forbidden());
            }
            return Err(Error::Conflict {
                code: "helper_transfer_unavailable",
                message: "Transfer requires a busy or idle ordinary helper with no close request and an active destination Bot or open Topic".into(),
            });
        }
        let handoff: Handoff = sqlx::query_as(
            "SELECT coalesce(s.title,'untitled') AS title, coalesce(s.description,'none') AS description,
                    coalesce(s.workspace_id,s.workspace_ref,'none') AS workspace, s.state,
                    coalesce(h.initial_instruction_summary,'none') AS initial_instruction,
                    coalesce(h.last_instruction_summary,'none') AS latest_instruction,
                    coalesce(h.last_reply_summary,'none') AS latest_reply
             FROM bot_helpers h JOIN sessions s USING(session_id) WHERE h.session_id=?",
        ).bind(session).fetch_one(&mut *tx).await?;
        let origin = topic.map_or_else(|| "main conversation".into(), |id| format!("Topic {id}"));
        let mut content = format!(
            "You now own Helper Session {session}.\nTransferred from Bot {bot} ({origin}).\nTitle: {}\nDescription: {}\nWorkspace: {}\nState: {}\nInitial instruction: {}\nLatest instruction: {}\nLatest reply: {}",
            handoff.title,
            handoff.description,
            handoff.workspace,
            handoff.state,
            handoff.initial_instruction,
            handoff.latest_instruction,
            handoff.latest_reply
        );
        if let Some(note) = input.note {
            content.push_str(&format!("\nHandoff note: {note}"));
        }
        content.push_str(&format!(
            "\nRead helper history with pontia bot helper check --session-id {session}"
        ));
        sqlx::query(
            "INSERT INTO bot_notifications(id,bot_id,source_session_id,content) VALUES(?,?,?,?)",
        )
        .bind(format!("transfer:{}", uuid::Uuid::now_v7()))
        .bind(&target_bot)
        .bind(session)
        .bind(content)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.notifications.wake.notify_one();
        self.conversation.helper_activity_changed(bot, topic);
        self.conversation
            .helper_activity_changed(&target_bot, target_topic);
        Ok(json!({"session_id": session, "bot_id":target_bot, "topic_id":target_topic}))
    }
}
