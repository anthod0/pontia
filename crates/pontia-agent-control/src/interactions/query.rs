use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};

use super::row::InteractionRow;
use super::{Interaction, InteractionError, InteractionPage, InteractionService, InteractionState};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    session: String,
    state: Option<InteractionState>,
    time: String,
    id: String,
}

impl InteractionService {
    pub async fn get(
        &self,
        session: &str,
        id: &str,
    ) -> std::result::Result<Interaction, InteractionError> {
        sqlx::query_as::<_, InteractionRow>(
            "SELECT * FROM interactions WHERE session_id=? AND interaction_id=?",
        )
        .bind(session)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(InteractionError::NotFound)?
        .view()
        .map_err(Into::into)
    }
    pub async fn list(
        &self,
        session: &str,
        state: Option<InteractionState>,
        limit: i64,
        cursor: Option<&str>,
    ) -> std::result::Result<InteractionPage, InteractionError> {
        if !(1..=200).contains(&limit) {
            return Err(Error::Domain("Invalid interaction limit".into()).into());
        }
        let cursor: Option<Cursor> = cursor
            .map(|value| {
                URL_SAFE_NO_PAD
                    .decode(value)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Cursor>(&bytes).ok())
                    .filter(|c| {
                        c.session == session
                            && c.state == state
                            && time::OffsetDateTime::parse(
                                &c.time,
                                &time::format_description::well_known::Rfc3339,
                            )
                            .is_ok()
                            && c.id
                                .strip_prefix("interaction_")
                                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                    })
                    .ok_or_else(|| Error::Domain("Invalid interaction cursor".into()))
            })
            .transpose()?;
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions WHERE session_id=?)")
                .bind(session)
                .fetch_one(&self.pool)
                .await?;
        if !exists {
            return Err(InteractionError::NotFound);
        }
        let ascending = state == Some(InteractionState::Pending);
        let direction = if ascending { "ASC" } else { "DESC" };
        let compare = if ascending { ">" } else { "<" };
        let sql = format!(
            "SELECT * FROM interactions WHERE session_id=? AND (? IS NULL OR state=?) AND (? IS NULL OR (requested_at,interaction_id) {compare} (?,?)) ORDER BY requested_at {direction},interaction_id {direction} LIMIT ?"
        );
        let mut interactions = sqlx::query_as::<_, InteractionRow>(&sql)
            .bind(session)
            .bind(state.as_ref().map(InteractionState::as_str))
            .bind(state.as_ref().map(InteractionState::as_str))
            .bind(cursor.as_ref().map(|c| &c.time))
            .bind(cursor.as_ref().map(|c| &c.time))
            .bind(cursor.as_ref().map(|c| &c.id))
            .bind(limit + 1)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(InteractionRow::view)
            .collect::<Result<Vec<_>>>()?;
        let next_cursor = if interactions.len() > limit as usize {
            interactions.truncate(limit as usize);
            let last = interactions.last().expect("positive limit");
            Some(
                URL_SAFE_NO_PAD.encode(
                    serde_json::to_vec(&Cursor {
                        session: session.into(),
                        state,
                        time: last.requested_at.clone(),
                        id: last.interaction_id.clone(),
                    })
                    .map_err(Error::from)?,
                ),
            )
        } else {
            None
        };
        Ok(InteractionPage {
            interactions,
            next_cursor,
        })
    }
}
