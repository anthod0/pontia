use pontia_agent_control::SessionView;
use pontia_core::{Error, Result};
use serde::Serialize;

use super::{APPLICATION_ID, Bot, ConversationService, ConversationUpdate};

/// Conditions that keep a Bot from being deleted; deletion never stops working Sessions or helpers.
#[derive(Debug, Default, Serialize)]
pub struct DeletionBlockers {
    /// A Bot Session is starting, working, waiting for an interaction, or receiving input.
    pub running: bool,
    /// Helpers the Bot has not closed.
    pub helpers: Vec<SessionView>,
}

impl DeletionBlockers {
    fn is_empty(&self) -> bool {
        !self.running && self.helpers.is_empty()
    }
}

impl ConversationService {
    pub async fn deletion_blockers(&self, bot_id: &str) -> Result<DeletionBlockers> {
        self.records.get(bot_id).await?;
        let activity = self.activity(bot_id);
        let pending = activity.has_pending_input() || activity.topic_lifecycle.try_write().is_err();
        self.blockers(bot_id, pending).await
    }

    async fn blockers(&self, bot_id: &str, pending_input: bool) -> Result<DeletionBlockers> {
        let mut running = pending_input;
        for session in self.chat_sessions(bot_id).await? {
            running |= self.session_running(&session).await?;
        }
        let helpers = crate::helpers::open_sessions(&self.control, bot_id, None, true).await?;
        Ok(DeletionBlockers { running, helpers })
    }

    /// Permanently deletes the Bot's chat, associations, and directory; Session records remain.
    pub async fn delete(&self, bot_id: &str) -> Result<()> {
        self.deactivate(bot_id, false).await.map(|_| ())
    }

    pub async fn archive(&self, bot_id: &str) -> Result<Bot> {
        self.deactivate(bot_id, true).await
    }

    pub async fn unarchive(&self, bot_id: &str) -> Result<Bot> {
        let _guard = self.lifecycle.lock().await;
        let bot = self.records.get(bot_id).await?;
        if bot.archived_at.is_none() {
            return Ok(bot);
        }
        let bot = self.records.set_archived(bot_id, false, None).await?;
        self.activity(bot_id).notify(ConversationUpdate::Reset);
        Ok(bot)
    }

    async fn deactivate(&self, bot_id: &str, archive: bool) -> Result<Bot> {
        // Serialize the last-active check with other archives and deletions before ending Sessions.
        let _guard = self.lifecycle.lock().await;
        let bot = self.records.get(bot_id).await?;
        if archive && bot.archived_at.is_some() {
            return Ok(bot);
        }
        let activity = self.activity(bot_id);
        // Input being delivered rejects at once instead of waiting for the Bot to answer.
        if activity.has_pending_input() {
            return Err(still_working(archive));
        }
        // Holding the delivery gate keeps input from starting a Bot Session during deletion,
        // and the recording gate keeps new chat messages out while they are deleted.
        let _topic_lifecycle = activity
            .topic_lifecycle
            .try_write()
            .map_err(|_| still_working(archive))?;
        let _delivery = activity.delivery.lock().await;
        let _recording = activity.recording.lock().await;
        let blockers = self.blockers(bot_id, activity.has_pending_input()).await?;
        if !blockers.is_empty() {
            return Err(blocked(archive, &blockers));
        }
        if archive && self.records.list().await?.len() == 1 {
            return Err(Error::Conflict {
                code: "last_active_bot",
                message: "Keep at least one Bot active".into(),
            });
        }
        // Each main Session is settled; end it so no runtime outlives its Bot. Its record remains.
        for session in self.chat_sessions(bot_id).await? {
            let state = self
                .control
                .queries()
                .session_snapshot(&session)
                .await?
                .ok_or_else(|| Error::NotFound(format!("Session {session} not found")))?
                .state;
            let ended = match state.as_str() {
                "exited" => true,
                "idle" => {
                    self.control
                        .session_commands()
                        .exit_if_idle(&session)
                        .await?
                }
                "error" | "interrupted" => {
                    self.control
                        .session_commands()
                        .terminate_session(&session)
                        .await?;
                    true
                }
                // The Session started working after the check above.
                _ => false,
            };
            if !ended {
                return Err(still_working(archive));
            }
        }
        let bot = if archive {
            let archived = self
                .records
                .set_archived(bot_id, true, self.on_target_invalidated)
                .await?;
            activity.handoff_messages.lock().unwrap().take();
            archived
        } else {
            self.records
                .delete(bot_id, self.on_target_invalidated)
                .await?;
            bot
        };
        if let Some(changes) = &self.target_changes {
            changes.notify_waiters();
        }
        activity.notify(ConversationUpdate::Reset);
        // Dropping the activity closes open chat streams for this Bot.
        if !archive {
            self.activity.lock().unwrap().remove(bot_id);
        }
        Ok(bot)
    }

    /// Main and Topic Sessions from every generation of this Bot, including retired ones.
    async fn chat_sessions(&self, bot_id: &str) -> Result<Vec<String>> {
        let mut sessions = Vec::new();
        for session in self
            .control
            .queries()
            .list_owned_sessions(APPLICATION_ID)
            .await?
        {
            if self
                .control
                .queries()
                .session_ownership(&session)
                .await?
                .is_some_and(|ownership| {
                    crate::session_reference::BotSessionRef::from_ownership(&ownership).is_some_and(
                        |reference| {
                            reference.bot_id == bot_id
                                && matches!(
                                    reference.role,
                                    super::BotRole::Bot | super::BotRole::Topic
                                )
                        },
                    )
                })
            {
                sessions.push(session);
            }
        }
        Ok(sessions)
    }

    async fn session_running(&self, session: &str) -> Result<bool> {
        let snapshot = self
            .control
            .queries()
            .session_snapshot(session)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session} not found")))?;
        Ok(match snapshot.state.as_str() {
            "exited" | "error" => false,
            "idle" | "interrupted" => {
                snapshot.has_unsettled_input
                    || snapshot
                        .turns
                        .iter()
                        .any(|turn| matches!(turn.state.as_str(), "queued" | "running"))
            }
            _ => true,
        })
    }
}

fn still_working(archive: bool) -> Error {
    blocked(
        archive,
        &DeletionBlockers {
            running: true,
            ..Default::default()
        },
    )
}

fn blocked(archive: bool, blockers: &DeletionBlockers) -> Error {
    let mut reasons = Vec::new();
    if blockers.running {
        reasons.push("the Bot is still working; wait until it finishes".to_owned());
    }
    if !blockers.helpers.is_empty() {
        let helpers = blockers
            .helpers
            .iter()
            .map(|helper| helper.session_id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        reasons.push(format!(
            "{} helper(s) are still open ({helpers}); close them first",
            blockers.helpers.len()
        ));
    }
    let (action, code) = if archive {
        ("archive", "bot_archive_blocked")
    } else {
        ("delete", "bot_delete_blocked")
    };
    Error::Conflict {
        code,
        message: format!("Cannot {action} this Bot: {}", reasons.join("; ")),
    }
}
