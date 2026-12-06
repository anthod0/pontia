use pontia_core::{Error, Result};

use super::row::InteractionRow;
use super::{
    Interaction, InteractionBlock, InteractionInput, InteractionRequest, InteractionService,
    timestamp,
};

impl InteractionBlock {
    fn fact(&self, session: &str, id: &str) -> crate::ReportedFact {
        let mut data = serde_json::json!({"interaction_id": id});
        if let Some(runtime) = &self.runtime_id {
            data["runtime_id"] = serde_json::json!(runtime);
        }
        crate::ReportedFact {
            session_id: session.into(),
            turn_id: self.turn_id.clone(),
            report_key: Some(format!("{}:{id}:interaction.blocked", self.key_prefix)),
            fact_type: pontia_core::domain::EventType::InteractionBlocked,
            data,
        }
    }
}

impl InteractionRequest {
    pub(crate) async fn insert(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        id: &str,
    ) -> Result<()> {
        if let Some(turn) = &self.turn_id {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM turns WHERE turn_id=? AND session_id=?)",
            )
            .bind(turn)
            .bind(&self.session_id)
            .fetch_one(&mut **tx)
            .await?;
            if !exists {
                return Err(Error::Domain(
                    "Interaction Turn does not belong to Session".into(),
                ));
            }
        }
        sqlx::query("INSERT INTO interactions(interaction_id,session_id,turn_id,type,title,description,options,allows_custom_text,state,requested_at,report_key,authorization_digest) VALUES(?,?,?,?,?,?,?,?, 'pending',?,?,?)")
            .bind(id).bind(&self.session_id).bind(&self.turn_id).bind(self.input.interaction_type().as_str()).bind(&self.title).bind(&self.description)
            .bind(serde_json::to_string(self.input.options())?).bind(self.input.allows_custom_text()).bind(timestamp()).bind(&self.report_key).bind(&self.authorization_digest)
            .execute(&mut **tx).await?;
        Ok(())
    }
}

pub(crate) enum InteractionWrite<'a> {
    Register(&'a InteractionRequest, &'a str),
    Settle {
        id: &'a str,
        key: &'a str,
        outcome: &'a str,
    },
}

impl InteractionWrite<'_> {
    pub(crate) async fn apply(&self, tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> Result<()> {
        match self {
            Self::Register(request, id) => request.insert(tx, id).await,
            Self::Settle { id, key, outcome } => {
                let updated = sqlx::query("UPDATE interactions SET settlement_report_key=?, settlement_outcome=?, state=CASE WHEN ?='expired' AND state IN ('pending','resolving') THEN 'expired' ELSE state END WHERE interaction_id=? AND (settlement_report_key IS NULL OR (settlement_report_key=? AND settlement_outcome=?))")
                    .bind(*key).bind(*outcome).bind(*outcome).bind(*id).bind(*key).bind(*outcome).execute(&mut **tx).await;
                match updated {
                    Ok(result) if result.rows_affected() > 0 => Ok(()),
                    Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(
                        Error::StateConflict("Interaction settlement key already used".into()),
                    ),
                    Err(error) => Err(error.into()),
                    Ok(_) => Err(Error::StateConflict(
                        "Conflicting interaction settlement".into(),
                    )),
                }
            }
        }
    }
}

impl InteractionService {
    pub async fn register(&self, request: impl Into<InteractionRequest>) -> Result<Interaction> {
        let request = request.into();
        if request.authorization_digest.len() != 64
            || !request
                .authorization_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Error::Domain(
                "Invalid interaction authorization digest".into(),
            ));
        }
        if request.report_key.trim().is_empty() {
            return Err(Error::Domain("Missing interaction report_key".into()));
        }
        {
            let mut awaiting = self.awaiting_reconnect.lock().await;
            if let Some(existing) = self.registered(&request).await? {
                awaiting.remove(&existing.interaction_id);
                return Ok(existing);
            }
        }
        let mut keys = std::collections::HashSet::new();
        let options = request.input.options();
        if request.title.trim().is_empty()
            || (!matches!(&request.input, InteractionInput::Text) && options.is_empty())
            || options.iter().any(|option| {
                option.key.trim().is_empty()
                    || option.label.trim().is_empty()
                    || !keys.insert(&option.key)
            })
        {
            return Err(Error::Domain("Invalid interaction".into()));
        }
        let id = format!("interaction_{}", uuid::Uuid::now_v7());
        let result = if let Some(block) = &request.blocked {
            self.events
                .write_interaction(
                    block.fact(&request.session_id, &id),
                    InteractionWrite::Register(&request, &id),
                )
                .await
        } else {
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            match request.insert(&mut tx, &id).await {
                Ok(()) => tx.commit().await.map_err(Into::into),
                Err(error) => Err(error),
            }
        };
        if let Err(error) = result {
            // A concurrent registration can win the unique key while this writer waits.
            return self.registered(&request).await?.ok_or(error);
        }
        self.notify(&request.session_id, &id);
        sqlx::query_as::<_, InteractionRow>("SELECT * FROM interactions WHERE interaction_id=?")
            .bind(id)
            .fetch_one(&self.pool)
            .await?
            .view()
    }

    pub async fn settle(
        &self,
        session: &str,
        registration_key: &str,
        digest: &str,
        key: &str,
        outcome: &str,
    ) -> Result<String> {
        let (interaction, original) = self
            .registration(session, registration_key)
            .await?
            .ok_or_else(|| Error::StateConflict("Unknown interaction registration".into()))?;
        if original != digest
            || key.is_empty()
            || !matches!(outcome, "resolved" | "expired" | "delivered")
        {
            return Err(Error::StateConflict(
                "Invalid interaction settlement".into(),
            ));
        }
        let id = interaction.interaction_id;
        let previous: Option<(String,String)> = sqlx::query_as("SELECT settlement_report_key,settlement_outcome FROM interactions WHERE interaction_id=? AND settlement_report_key IS NOT NULL")
            .bind(&id).fetch_optional(&self.pool).await?;
        if let Some((stored_key, stored_outcome)) = previous {
            if stored_key == key && stored_outcome == outcome {
                return Ok(id);
            }
            return Err(Error::StateConflict(
                "Conflicting interaction settlement".into(),
            ));
        }
        let block: Option<(String, Option<String>, String)> = sqlx::query_as("SELECT report_key,turn_id,payload FROM events WHERE session_id=? AND event_type='interaction.blocked' AND json_extract(payload,'$.interaction_id')=?")
            .bind(session).bind(&id).fetch_optional(&self.pool).await?;
        let write = InteractionWrite::Settle {
            id: &id,
            key,
            outcome,
        };
        if let Some((blocked_key, turn_id, payload)) = block {
            let prefix = blocked_key
                .strip_suffix(":interaction.blocked")
                .ok_or_else(|| Error::Domain("Invalid blocked event key".into()))?;
            self.events
                .write_interaction(
                    crate::ReportedFact {
                        session_id: session.into(),
                        turn_id,
                        report_key: Some(format!("{prefix}:interaction.unblocked")),
                        fact_type: pontia_core::domain::EventType::InteractionUnblocked,
                        data: serde_json::from_str(&payload)?,
                    },
                    write,
                )
                .await?;
        } else {
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            write.apply(&mut tx).await?;
            tx.commit().await?;
        }
        self.notify(session, &id);
        Ok(id)
    }

    pub async fn registration(
        &self,
        session: &str,
        key: &str,
    ) -> Result<Option<(Interaction, String)>> {
        let Some(mut row) = sqlx::query_as::<_, InteractionRow>(
            "SELECT * FROM interactions WHERE session_id=? AND report_key=?",
        )
        .bind(session)
        .bind(key)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        let digest = row
            .authorization_digest
            .take()
            .ok_or_else(|| Error::Domain("Missing stored authorization digest".into()))?;
        Ok(Some((row.view()?, digest)))
    }

    pub async fn registered(&self, request: &InteractionRequest) -> Result<Option<Interaction>> {
        let Some((stored, digest)) = self
            .registration(&request.session_id, &request.report_key)
            .await?
        else {
            return Ok(None);
        };
        let block: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT report_key, turn_id, json_extract(payload,'$.runtime_id') FROM events
             WHERE session_id=? AND event_type='interaction.blocked'
               AND json_extract(payload,'$.interaction_id')=?",
        )
        .bind(&request.session_id)
        .bind(&stored.interaction_id)
        .fetch_optional(&self.pool)
        .await?;
        let expected = request.blocked.as_ref().map(|b| {
            (
                format!(
                    "{}:{}:interaction.blocked",
                    b.key_prefix, stored.interaction_id
                ),
                b.turn_id.clone(),
                b.runtime_id.clone(),
            )
        });
        if digest != request.authorization_digest
            || stored.turn_id != request.turn_id
            || stored.title != request.title
            || stored.description != request.description
            || stored.interaction_type != request.input.interaction_type()
            || stored.options != request.input.options()
            || stored.allows_custom_text != request.input.allows_custom_text()
            || block != expected
        {
            return Err(Error::StateConflict(format!(
                "Different interaction content for report_key {}",
                request.report_key
            )));
        }
        Ok(Some(stored))
    }
}
