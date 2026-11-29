use pontia_agent_control::interactions::{
    InteractionBlock, InteractionInput, InteractionOption, InteractionRequest, InteractionResponse,
    InteractionState,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};

use crate::peer::{Peer, State, field};

pub(crate) struct PendingInteraction {
    native: String,
    resolving: bool,
}

pub(crate) async fn event(
    peer: &Peer,
    state: &mut State,
    host: &str,
    params: &Value,
) -> Result<Value> {
    let event = &params["event"];
    let native = field(event, "interaction_key")?;
    match event["kind"].as_str() {
        Some("interaction_requested") => {
            let blocking = event["blocking"].as_bool().ok_or_else(expired)?;
            let key = field(params, "report_key")?;
            if key != format!("claude:{host}:{native}") {
                return Err(Error::StateConflict(
                    "Claude permission key does not match request".into(),
                ));
            }
            let title = field(event, "title")?;
            let description = event["description"].as_str().ok_or_else(expired)?;
            let options: Vec<InteractionOption> = serde_json::from_value(event["options"].clone())?;
            if title.chars().count() > 256
                || description.chars().count() > 4000
                || !(1..=8).contains(&options.len())
                || options.iter().any(|o| {
                    o.label.is_empty() || o.label.chars().count() > 200 || o.key.is_empty()
                })
            {
                return Err(Error::Domain("Invalid Claude interaction content".into()));
            }
            let request = InteractionRequest {
                report_key: key.into(),
                authorization_digest: field(event, "authorization_digest")?.into(),
                blocked: blocking.then(|| InteractionBlock {
                    key_prefix: format!("claude:{host}"),
                    runtime_id: Some(peer.runtime.clone()),
                    turn_id: None,
                }),
                session_id: peer.session.clone(),
                // canUseTool identifies a callback, not a user input. In particular,
                // background work must never be assigned to the latest Inbox Turn.
                turn_id: None,
                title: title.into(),
                description: Some(description.into()),
                input: InteractionInput::Choice {
                    options,
                    allows_custom_text: match event.get("allows_custom_text") {
                        Some(value) => value.as_bool().ok_or_else(expired)?,
                        None => false,
                    },
                },
            };
            let interaction = {
                match peer.interactions.register(request).await {
                    Ok(stored) => stored,
                    Err(error @ Error::StateConflict(_)) => {
                        if let Some((stored, _)) =
                            peer.interactions.registration(&peer.session, key).await?
                        {
                            peer.interactions
                                .expire(&peer.session, &stored.interaction_id)
                                .await?;
                            if let Some(permission) =
                                state.interactions.get_mut(&stored.interaction_id)
                            {
                                permission.resolving = true;
                            }
                        }
                        return Err(error);
                    }
                    Err(error) => return Err(error),
                }
            };
            if state.closed || state.unavailable.is_some() {
                peer.interactions
                    .expire(&peer.session, &interaction.interaction_id)
                    .await?;
                return Ok(
                    json!({"accepted":true,"interaction_id":interaction.interaction_id,"ended":true}),
                );
            }
            if matches!(
                interaction.state,
                InteractionState::Pending | InteractionState::Resolving
            ) {
                state
                    .interactions
                    .entry(interaction.interaction_id.clone())
                    .or_insert_with(|| PendingInteraction {
                        native: native.into(),
                        resolving: false,
                    });
            }
            return Ok(
                json!({"accepted": true, "interaction_id": interaction.interaction_id,
                "ended": matches!(interaction.state, InteractionState::Resolved | InteractionState::Expired)}),
            );
        }
        Some("interaction_settled") => {
            let registration = field(params, "registration_key")?;
            let key = field(params, "report_key")?;
            let outcome = field(event, "outcome")?;
            if registration != format!("claude:{host}:{native}")
                || key != format!("{registration}:settled")
                || !matches!(outcome, "resolved" | "expired")
            {
                return Err(Error::StateConflict(
                    "Invalid Claude permission settlement".into(),
                ));
            }
            let id = peer
                .interactions
                .settle(
                    &peer.session,
                    registration,
                    field(event, "authorization_digest")?,
                    key,
                    outcome,
                )
                .await?;
            state.interactions.remove(&id);
        }
        _ => return Err(expired()),
    }
    Ok(json!({"accepted": true}))
}

fn peer_answer(response: &InteractionResponse) -> Result<(&str, &str)> {
    match response {
        InteractionResponse::Choice {
            option_key: Some(option),
            custom_text: None,
        } => Ok(("option", option)),
        InteractionResponse::Choice {
            option_key: None,
            custom_text: Some(text),
        } => Ok(("custom_text", text)),
        _ => Err(Error::Domain(
            "Expected a single Claude interaction answer".into(),
        )),
    }
}

pub(crate) async fn resolve(peer: &Peer, id: &str, response: &InteractionResponse) -> Result<()> {
    let (field, value) = peer_answer(response)?;
    let native = {
        let mut state = peer.state.lock().await;
        if state.closed || state.closing || state.unavailable.is_some() {
            return Err(expired());
        }
        let permission = state
            .interactions
            .get_mut(id)
            .filter(|p| !p.resolving)
            .ok_or_else(expired)?;
        permission.resolving = true;
        permission.native.clone()
    };
    let connection = peer.connection()?.clone();
    let command = json!({"method": "interaction", "interaction_key": native, (field): value});
    // Once claimed, delivery is observed independently of the HTTP caller. Never
    // replay a choice, and never hold the state lock while the reader processes facts.
    tokio::spawn(async move { connection.request(command).await.map(|_| ()) })
        .await
        .map_err(|_| Error::ControlUnknown("Claude Code approval observer stopped".into()))?
}

pub(crate) async fn expire_all(peer: &Peer, state: &mut State) {
    for (id, _) in std::mem::take(&mut state.interactions) {
        if let Err(error) = peer.interactions.expire(&peer.session, &id).await {
            tracing::warn!(session=%peer.session, %error, "Claude Code approval expiration failed");
        }
    }
    // Losing the host/control channel is not an SDK unblock or a Turn result.
}

fn expired() -> Error {
    Error::StateConflict("Claude Code approval expired".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_expects_one_choice_answer() {
        for invalid in [
            json!({}),
            json!({"option_key": "allow", "custom_text": "deny"}),
            json!({"option_keys": ["allow"]}),
            json!({"text": "allow"}),
        ] {
            let response = serde_json::from_value(invalid).unwrap();
            assert!(peer_answer(&response).is_err());
        }
    }
}
