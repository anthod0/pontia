use super::{NativeKind, forms::sync_form_state, permission::permission_response};
use crate::{api, shared::Shared};
use pontia_agent_control::interactions::InteractionResponse;
use pontia_core::{Error, Result};
use std::{collections::HashMap, sync::Arc};

pub(super) async fn resolve(
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    interaction: &str,
    response: &InteractionResponse,
) -> Result<()> {
    let service = shared.interaction_service()?;
    let native = shared
        .interactions
        .lock()
        .await
        .associations
        .get(interaction)
        .filter(|native| native.session == session && native.deliverable)
        .cloned()
        .ok_or_else(|| Error::StateConflict("Native interaction expired".into()))?;
    let _operation = shared.lock_session(&native.native_session).await;
    let current = shared
        .interactions
        .lock()
        .await
        .associations
        .get(interaction)
        .filter(|current| current.session == session && current.deliverable)
        .cloned()
        .ok_or_else(|| Error::StateConflict("Native interaction expired".into()))?;
    match &native.kind {
        NativeKind::Permission { request_id } => {
            let (decision, message) = permission_response(response)?;
            client
                .reply_permission(
                    &native.native_session,
                    request_id,
                    decision,
                    message.as_deref(),
                )
                .await?;
            shared
                .interactions
                .lock()
                .await
                .associations
                .get_mut(interaction)
                .expect("OpenCode interaction association retained")
                .deliverable = false;
        }
        NativeKind::Form { form_id, field_key } => {
            let key = (native.native_session.clone(), form_id.clone());
            let mut form = shared
                .interactions
                .lock()
                .await
                .forms
                .get(&key)
                .cloned()
                .ok_or_else(|| Error::StateConflict("OpenCode form expired".into()))?;
            let field = form
                .info
                .fields
                .iter()
                .find(|field| field.key() == field_key)
                .ok_or_else(|| Error::Domain("OpenCode form field is missing".into()))?;
            form.answers
                .insert(field_key.clone(), field.answer(response)?);
            form.answered.insert(field_key.clone());
            let mut settled = current;
            settled.deliverable = false;
            let mut associations = HashMap::new();
            associations.insert(interaction.to_owned(), Some(settled));
            if let Err(error) =
                sync_form_state(shared, service, client, &key, form, associations).await
            {
                let mut state = shared.interactions.lock().await;
                state.associations.remove(interaction);
                if let Some(form) = state.forms.get_mut(&key) {
                    form.interactions.remove(field_key);
                }
                return Err(error);
            }
        }
    }
    Ok(())
}
