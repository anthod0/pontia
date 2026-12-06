use super::{
    FormInfo, NativeForm, NativeInteraction, NativeKind, current_turn,
    fields::{ConditionState, FormField},
    root_session,
};
use crate::{api, shared::Shared};
use pontia_agent_control::{
    EventIngestService,
    interactions::{
        InteractionBlock, InteractionRequest, InteractionService,
        InteractionState as StoredInteractionState, authorization_digest,
    },
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub async fn observe_form(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    value: Value,
) -> Result<()> {
    let info: FormInfo = serde_json::from_value(value)?;
    if info.session_id == "global" {
        return client
            .cancel_form("global", &info.id, "Pontia does not handle global forms")
            .await;
    }
    if info.fields.iter().any(FormField::hidden) {
        return client
            .cancel_form(
                &info.session_id,
                &info.id,
                "Pontia does not handle hidden form fields",
            )
            .await;
    }
    let Some((session, _root_native)) = root_session(events, client, &info.session_id).await?
    else {
        return Ok(());
    };
    let turn_id = current_turn(events, &session).await?;
    let key = (info.session_id.clone(), info.id.clone());
    {
        let mut state = shared.interactions.lock().await;
        state.forms.entry(key.clone()).or_insert_with(|| {
            let answers = info
                .fields
                .iter()
                .filter_map(|field| {
                    field
                        .default_answer()
                        .map(|answer| (field.key().to_owned(), answer))
                })
                .collect();
            NativeForm {
                info: info.clone(),
                session,
                turn_id,
                answers,
                answered: HashSet::new(),
                interactions: HashMap::new(),
                submitted: false,
            }
        });
    }
    sync_form(shared, client, &key).await
}

async fn sync_form(
    shared: &Arc<Shared>,
    client: &api::Client,
    key: &(String, String),
) -> Result<()> {
    let service = shared.interaction_service()?;
    let form = shared.interactions.lock().await.forms.get(key).cloned();
    let Some(form) = form else {
        return Ok(());
    };
    sync_form_state(shared, service, client, key, form, HashMap::new()).await
}

pub(super) async fn sync_form_state(
    shared: &Arc<Shared>,
    service: &InteractionService,
    client: &api::Client,
    key: &(String, String),
    mut form: NativeForm,
    mut associations: HashMap<String, Option<NativeInteraction>>,
) -> Result<()> {
    for field in &form.info.fields {
        let field_key = field.key().to_owned();
        if field.condition_state(&form.answers) == ConditionState::Inactive {
            form.answers.remove(&field_key);
            form.answered.remove(&field_key);
            if let Some(id) = form.interactions.get(&field_key).cloned() {
                let native = match associations.get(&id) {
                    Some(native) => native.clone(),
                    None => shared
                        .interactions
                        .lock()
                        .await
                        .associations
                        .get(&id)
                        .cloned(),
                };
                if let Some(native) = native {
                    service
                        .settle(
                            &native.session,
                            &native.report_key,
                            &native.digest,
                            &format!("{}:inactive", native.report_key),
                            if native.deliverable {
                                "expired"
                            } else {
                                "delivered"
                            },
                        )
                        .await?;
                    associations.insert(id.clone(), None);
                }
                form.interactions.remove(&field_key);
            }
            continue;
        }
        if form.interactions.contains_key(&field_key) || form.answered.contains(&field_key) {
            continue;
        }
        let report_key = format!(
            "opencode:{}:form:{}:{}",
            form.info.session_id, form.info.id, field_key
        );
        let digest = authorization_digest(json!([form.info, field]));
        let registration = InteractionRequest {
            report_key: report_key.clone(),
            authorization_digest: digest.clone(),
            blocked: Some(InteractionBlock {
                key_prefix: format!("opencode:{}", form.info.session_id),
                runtime_id: None,
                turn_id: form.turn_id.clone(),
            }),
            session_id: form.session.clone(),
            turn_id: form.turn_id.clone(),
            title: field.title().to_owned(),
            description: Some(field.description(&form.info.title)),
            input: field.input(),
        };
        let interaction = service.register(registration).await?;
        let deliverable = match interaction.state {
            StoredInteractionState::Pending | StoredInteractionState::Resolving => true,
            StoredInteractionState::Resolved => {
                let response = interaction.response.as_ref().ok_or_else(|| {
                    Error::StateConflict("Resolved OpenCode form field has no response".into())
                })?;
                form.answers
                    .insert(field_key.clone(), field.answer(response)?);
                form.answered.insert(field_key.clone());
                false
            }
            StoredInteractionState::Expired => false,
        };
        if interaction.state == StoredInteractionState::Expired {
            form.interactions
                .insert(field_key, interaction.interaction_id.clone());
            associations.insert(
                interaction.interaction_id,
                Some(NativeInteraction {
                    session: form.session.clone(),
                    native_session: form.info.session_id.clone(),
                    report_key,
                    digest,
                    kind: NativeKind::Form {
                        form_id: form.info.id.clone(),
                        field_key: field.key().to_owned(),
                    },
                    deliverable: false,
                }),
            );
            continue;
        }
        form.interactions
            .insert(field_key.clone(), interaction.interaction_id.clone());
        associations.insert(
            interaction.interaction_id,
            Some(NativeInteraction {
                session: form.session.clone(),
                native_session: form.info.session_id.clone(),
                report_key,
                digest,
                kind: NativeKind::Form {
                    form_id: form.info.id.clone(),
                    field_key,
                },
                deliverable,
            }),
        );
    }
    let active = form
        .info
        .fields
        .iter()
        .filter(|field| field.condition_state(&form.answers) == ConditionState::Active)
        .collect::<Vec<_>>();
    let ready = !active.is_empty()
        && active
            .iter()
            .all(|field| form.answered.contains(field.key()));
    if ready && !form.submitted {
        client
            .reply_form(
                &form.info.session_id,
                &form.info.id,
                Value::Object(form.answers.clone()),
            )
            .await?;
        form.submitted = true;
    }
    let mut state = shared.interactions.lock().await;
    for (id, association) in associations {
        match association {
            Some(association) => {
                state.associations.insert(id, association);
            }
            None => {
                state.associations.remove(&id);
            }
        }
    }
    state.forms.insert(key.clone(), form);
    Ok(())
}
