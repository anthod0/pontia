use pontia_storage_sqlite::models::turns::TurnRow;
use pontia_storage_sqlite::repositories::turns::SqliteTurnRepository;

use super::{
    TurnTimelineDirection, TurnTimelinePage, TurnTimelineService, TurnTimelineServiceError,
};
use crate::ControlQueryService;

impl TurnTimelineService {
    pub async fn page(
        &self,
        session_id: String,
        direction: TurnTimelineDirection,
        anchor_turn_id: Option<String>,
        limit: usize,
    ) -> Result<TurnTimelinePage, TurnTimelineServiceError> {
        let mut service = self.request_scope();
        let turns = service.prepare_turns(&session_id).await?;
        let history_source = service.history_source;
        if turns.is_empty() {
            if anchor_turn_id.is_some() {
                return Err(TurnTimelineServiceError::TurnNotFound);
            }
            let items = service.read_session_page(&session_id, &turns, &[]).await?;
            return Ok(TurnTimelinePage {
                session_id,
                direction,
                items,
                next_turn_id: None,
                history_source,
            });
        }

        let anchor_index = anchor_turn_id
            .as_deref()
            .map(|anchor| {
                turns
                    .iter()
                    .position(|turn| turn.turn_id == anchor)
                    .ok_or(TurnTimelineServiceError::TurnNotFound)
            })
            .transpose()?;
        let directional = match direction {
            TurnTimelineDirection::Forward => turns
                .iter()
                .skip(anchor_index.unwrap_or(0))
                .collect::<Vec<_>>(),
            TurnTimelineDirection::Backward => turns
                .iter()
                .take(anchor_index.map_or(turns.len(), |index| index + 1))
                .rev()
                .collect::<Vec<_>>(),
        };
        let next_turn_id = directional.get(limit).map(|turn| turn.turn_id.clone());
        let mut selected = directional.into_iter().take(limit).collect::<Vec<_>>();
        if direction == TurnTimelineDirection::Backward {
            selected.reverse();
        }
        let items = service.read_batch(&session_id, &turns, selected).await?;
        Ok(TurnTimelinePage {
            session_id,
            direction,
            items,
            next_turn_id,
            history_source,
        })
    }

    pub(super) async fn prepare_turns(
        &mut self,
        session_id: &str,
    ) -> Result<Vec<TurnRow>, TurnTimelineServiceError> {
        let session = ControlQueryService::new(self.pool.clone())
            .get_session(session_id)
            .await?
            .ok_or(TurnTimelineServiceError::SessionNotFound)?;

        self.try_recover_history(session_id).await;
        let mut turns = SqliteTurnRepository::new(self.pool.clone())
            .list_turns(session_id)
            .await?;
        let mut history_source = None;
        let binding = crate::AgentBindingService::new(self.pool.clone())
            .binding_for_session(session_id)
            .await?;
        if binding.is_none()
            && self
                .clients
                .data(&session.client_type)
                .is_some_and(|data| data.timeline_uses_lifecycle_anchors())
            && matches!(session.state.as_str(), "starting" | "created")
        {
            return Err(TurnTimelineServiceError::Pending(
                "Waiting for native session binding".into(),
            ));
        }
        if self.require_source && binding.is_none() {
            return Err(TurnTimelineServiceError::SourceUnavailable);
        }
        if let Some(binding) = binding
            && let Some(history) = self.native_history(&binding).await
            && let Some(selection) = history
                .select_timeline(
                    turns
                        .iter()
                        .map(
                            |turn| crate::client_contract::raw_transcripts::SessionTimelineTurn {
                                turn_id: turn.turn_id.clone(),
                                head_cursor: turn.head_cursor.clone(),
                                tail_cursor: turn.tail_cursor.clone(),
                            },
                        )
                        .collect(),
                    self.history_source,
                )
                .await
                .map_err(super::source::classify_adapter_error)?
        {
            history_source = Some(selection.source);
            let mut by_id: std::collections::HashMap<_, _> = turns
                .into_iter()
                .map(|turn| (turn.turn_id.clone(), turn))
                .collect();
            turns = selection
                .turn_ids
                .into_iter()
                .filter_map(|id| by_id.remove(&id))
                .collect();
        }
        self.history_source = history_source;
        Ok(turns)
    }

    pub(super) async fn read_batch(
        &self,
        session_id: &str,
        turns: &[TurnRow],
        selected: Vec<&TurnRow>,
    ) -> Result<Vec<crate::TurnTimelineItem>, TurnTimelineServiceError> {
        let mut readable = selected;
        let mut session_page = true;
        let items = loop {
            let result = if session_page {
                self.read_session_page(session_id, turns, &readable).await
            } else {
                self.read_selected_turns(session_id, turns, &readable).await
            };
            match result {
                Ok(items) => break items,
                Err(TurnTimelineServiceError::TimelineInvalid { turn_id }) => {
                    let Some(index) = readable.iter().position(|turn| turn.turn_id == turn_id)
                    else {
                        return Err(TurnTimelineServiceError::TimelineInvalid { turn_id });
                    };
                    readable.remove(index);
                    if readable.is_empty() {
                        break Vec::new();
                    }
                    session_page = false;
                }
                Err(error) => return Err(error),
            }
        };

        Ok(items)
    }
}
