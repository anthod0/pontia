use super::{NativeInteraction, NativeKind, PermissionRequest, current_turn, root_session};
use crate::{api, shared::Shared};
use pontia_agent_control::{
    EventIngestService,
    interactions::{
        InteractionBlock, InteractionInput, InteractionIntent, InteractionOption,
        InteractionRequest, InteractionResponse, InteractionState as StoredInteractionState,
        authorization_digest,
    },
};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::sync::Arc;

pub async fn observe_permission(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    value: Value,
) -> Result<()> {
    let request: PermissionRequest = serde_json::from_value(value.clone())?;
    let Some((session, _root_native)) = root_session(events, client, &request.session_id).await?
    else {
        return Ok(());
    };
    let report_key = format!("opencode:{}:perm:{}", request.session_id, request.id);
    let digest = authorization_digest(value);
    let turn_id = current_turn(events, &session).await?;
    let description = permission_description(&request);
    let registration = InteractionRequest {
        report_key: report_key.clone(),
        authorization_digest: digest.clone(),
        blocked: Some(InteractionBlock {
            key_prefix: format!("opencode:{}", request.session_id),
            runtime_id: None,
            turn_id: turn_id.clone(),
        }),
        session_id: session.clone(),
        turn_id,
        title: request.action.clone(),
        description,
        input: InteractionInput::Choice {
            options: vec![
                InteractionOption {
                    key: "once".into(),
                    label: "Allow once".into(),
                    intent: InteractionIntent::Positive,
                },
                InteractionOption {
                    key: "always".into(),
                    label: "Always allow".into(),
                    intent: InteractionIntent::Positive,
                },
                InteractionOption {
                    key: "reject".into(),
                    label: "Reject".into(),
                    intent: InteractionIntent::Negative,
                },
            ],
            allows_custom_text: true,
        },
    };
    let interaction = shared.interaction_service()?.register(registration).await?;
    if matches!(
        interaction.state,
        StoredInteractionState::Resolved | StoredInteractionState::Expired
    ) {
        return Ok(());
    }
    shared.interactions.lock().await.associations.insert(
        interaction.interaction_id,
        NativeInteraction {
            session,
            native_session: request.session_id,
            report_key,
            digest,
            kind: NativeKind::Permission {
                request_id: request.id,
            },
            deliverable: true,
        },
    );
    Ok(())
}

fn permission_description(request: &PermissionRequest) -> Option<String> {
    let resources = request.resources.join(", ");
    match (&request.message, resources.is_empty()) {
        (Some(message), false) => Some(format!("{message}\n{resources}")),
        (Some(message), true) => Some(message.clone()),
        (None, false) => Some(resources),
        (None, true) => None,
    }
}

pub(super) fn permission_response(
    response: &InteractionResponse,
) -> Result<(&str, Option<String>)> {
    match response {
        InteractionResponse::Choice {
            option_key: Some(option),
            custom_text: None,
        } if matches!(option.as_str(), "once" | "always" | "reject") => Ok((option, None)),
        InteractionResponse::Choice {
            option_key: None,
            custom_text: Some(message),
        } => Ok(("reject", Some(message.clone()))),
        _ => Err(Error::Domain(
            "Response does not match the OpenCode permission request".into(),
        )),
    }
}
