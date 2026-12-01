use crate::{api, shared::Shared};
use pontia_agent_control::{
    EventIngestService,
    client_contract::{ClientInteractions, ClientOperation},
    interactions::{
        InteractionBlock, InteractionInput, InteractionIntent, InteractionOption,
        InteractionRequest, InteractionResponse, InteractionService,
        InteractionState as StoredInteractionState, authorization_digest,
    },
};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
struct PermissionRequest {
    id: String,
    #[serde(rename = "sessionID")]
    session_id: String,
    action: String,
    resources: Vec<String>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct FormInfo {
    id: String,
    #[serde(rename = "sessionID")]
    session_id: String,
    title: String,
    fields: Vec<FormField>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct FieldBase {
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    when: Vec<When>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct When {
    key: String,
    op: WhenOperation,
    value: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WhenOperation {
    Eq,
    Ne,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConditionState {
    Active,
    Inactive,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct FormOption {
    value: String,
    label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum FormField {
    String {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        options: Option<Vec<FormOption>>,
        #[serde(default)]
        custom: bool,
        #[serde(default)]
        default: Option<String>,
    },
    Multiselect {
        #[serde(flatten)]
        base: FieldBase,
        options: Vec<FormOption>,
        #[serde(default)]
        custom: bool,
        #[serde(default)]
        default: Option<Vec<String>>,
    },
    Number {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        minimum: Option<f64>,
        #[serde(default)]
        maximum: Option<f64>,
        #[serde(default)]
        default: Option<f64>,
    },
    Integer {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        minimum: Option<f64>,
        #[serde(default)]
        maximum: Option<f64>,
        #[serde(default)]
        default: Option<f64>,
    },
    Boolean {
        #[serde(flatten)]
        base: FieldBase,
        #[serde(default)]
        default: Option<bool>,
    },
    External {
        key: String,
        url: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
}

impl FormField {
    fn key(&self) -> &str {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => &base.key,
            Self::External { key, .. } => key,
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => base.title.as_deref().unwrap_or(&base.key),
            Self::External { key, title, .. } => title.as_deref().unwrap_or(key),
        }
    }

    fn hidden(&self) -> bool {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => base.hidden,
            Self::External { .. } => false,
        }
    }

    fn condition_state(&self, answers: &Map<String, Value>) -> ConditionState {
        let conditions = match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => &base.when,
            Self::External { .. } => return ConditionState::Active,
        };
        if conditions
            .iter()
            .any(|condition| !answers.contains_key(&condition.key))
        {
            return ConditionState::Inactive;
        }
        if conditions.iter().all(|condition| {
            let Some(answer) = answers.get(&condition.key) else {
                return false;
            };
            let matched = answer
                .as_array()
                .is_some_and(|values| values.iter().any(|value| value == &condition.value))
                || answer == &condition.value;
            match condition.op {
                WhenOperation::Eq => matched,
                WhenOperation::Ne => !matched,
            }
        }) {
            ConditionState::Active
        } else {
            ConditionState::Inactive
        }
    }

    fn description(&self, form_title: &str) -> String {
        match self {
            Self::String { base, .. }
            | Self::Multiselect { base, .. }
            | Self::Number { base, .. }
            | Self::Integer { base, .. }
            | Self::Boolean { base, .. } => match &base.description {
                Some(detail) => format!("{form_title}: {detail}"),
                None => form_title.to_owned(),
            },
            Self::External {
                url, description, ..
            } => match description {
                Some(detail) => format!("{form_title}: {detail}\n{url}"),
                None => format!("{form_title}: {url}"),
            },
        }
    }

    fn default_answer(&self) -> Option<Value> {
        match self {
            Self::String { default, .. } => default.clone().map(Value::String),
            Self::Multiselect { default, .. } => default.clone().map(|value| json!(value)),
            Self::Number { default, .. } | Self::Integer { default, .. } => default
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number),
            Self::Boolean { default, .. } => default.map(Value::Bool),
            Self::External { .. } => None,
        }
    }

    fn input(&self) -> InteractionInput {
        let options = |items: &[FormOption]| {
            items
                .iter()
                .map(|option| InteractionOption {
                    key: option.value.clone(),
                    label: option.label.clone(),
                    intent: InteractionIntent::Positive,
                })
                .collect()
        };
        match self {
            Self::String {
                options: Some(items),
                custom,
                ..
            } => InteractionInput::Choice {
                options: options(items),
                allows_custom_text: *custom,
            },
            Self::Multiselect {
                options: items,
                custom,
                ..
            } => InteractionInput::MultiSelect {
                options: options(items),
                allows_custom_text: *custom,
            },
            Self::Boolean { .. } => InteractionInput::Choice {
                options: vec![
                    InteractionOption {
                        key: "true".into(),
                        label: "Yes".into(),
                        intent: InteractionIntent::Positive,
                    },
                    InteractionOption {
                        key: "false".into(),
                        label: "No".into(),
                        intent: InteractionIntent::Negative,
                    },
                ],
                allows_custom_text: false,
            },
            _ => InteractionInput::Text,
        }
    }

    fn answer(&self, response: &InteractionResponse) -> Result<Value> {
        match (self, response) {
            (
                Self::String {
                    options: Some(_), ..
                },
                InteractionResponse::Choice {
                    option_key,
                    custom_text,
                },
            ) => custom_text
                .as_ref()
                .or(option_key.as_ref())
                .cloned()
                .map(Value::String)
                .ok_or_else(|| Error::Domain("OpenCode string choice requires an answer".into())),
            (
                Self::Multiselect { .. },
                InteractionResponse::MultiSelect {
                    option_keys,
                    custom_text,
                },
            ) => {
                let mut values = option_keys.clone();
                if let Some(custom) = custom_text {
                    values.push(custom.clone());
                }
                Ok(json!(values))
            }
            (
                Self::Boolean { .. },
                InteractionResponse::Choice {
                    option_key,
                    custom_text: None,
                },
            ) => match option_key.as_deref() {
                Some("true") => Ok(json!(true)),
                Some("false") => Ok(json!(false)),
                _ => Err(Error::Domain(
                    "OpenCode boolean field requires yes or no".into(),
                )),
            },
            (Self::String { options: None, .. }, InteractionResponse::Text { text }) => {
                Ok(json!(text))
            }
            (
                Self::Number {
                    minimum, maximum, ..
                },
                InteractionResponse::Text { text },
            ) => number(text, false, *minimum, *maximum),
            (
                Self::Integer {
                    minimum, maximum, ..
                },
                InteractionResponse::Text { text },
            ) => number(text, true, *minimum, *maximum),
            (Self::External { .. }, InteractionResponse::Text { .. }) => Ok(json!(true)),
            _ => Err(Error::Domain(
                "Response does not match the OpenCode form field".into(),
            )),
        }
    }
}

fn number(text: &str, integer: bool, minimum: Option<f64>, maximum: Option<f64>) -> Result<Value> {
    let value: f64 = text
        .parse()
        .map_err(|_| Error::Domain("OpenCode form field requires a number".into()))?;
    if !value.is_finite() || integer && value.fract() != 0.0 {
        return Err(Error::Domain(if integer {
            "OpenCode form field requires an integer".into()
        } else {
            "OpenCode form field requires a finite number".into()
        }));
    }
    if minimum.is_some_and(|minimum| value < minimum)
        || maximum.is_some_and(|maximum| value > maximum)
    {
        return Err(Error::Domain(
            "OpenCode form field answer is outside the allowed range".into(),
        ));
    }
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| Error::Domain("OpenCode form field requires a finite number".into()))
}

#[derive(Clone)]
enum NativeKind {
    Permission { request_id: String },
    Form { form_id: String, field_key: String },
}

#[derive(Clone)]
struct NativeInteraction {
    session: String,
    native_session: String,
    report_key: String,
    digest: String,
    kind: NativeKind,
    deliverable: bool,
}

#[derive(Clone)]
struct NativeForm {
    info: FormInfo,
    session: String,
    turn_id: Option<String>,
    answers: Map<String, Value>,
    answered: HashSet<String>,
    interactions: HashMap<String, String>,
    submitted: bool,
}

#[derive(Default)]
pub struct AssociationState {
    associations: HashMap<String, NativeInteraction>,
    forms: HashMap<(String, String), NativeForm>,
}

pub struct OpenCodeInteractions {
    shared: Arc<Shared>,
}

impl OpenCodeInteractions {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

impl ClientInteractions for OpenCodeInteractions {
    fn resolve<'a>(
        &'a self,
        _events: EventIngestService,
        session: &'a str,
        interaction: &'a str,
        response: &'a InteractionResponse,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let client = self.shared.manager()?.ensure().await?.client;
            resolve(&self.shared, &client, session, interaction, response).await
        })
    }
}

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

async fn sync_form_state(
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

async fn resolve(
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

fn permission_response(response: &InteractionResponse) -> Result<(&str, Option<String>)> {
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

pub async fn settle_permission(shared: &Arc<Shared>, native: &str, request: &str) -> Result<()> {
    settle_matching(shared, |item| {
        item.native_session == native
            && matches!(&item.kind, NativeKind::Permission { request_id } if request_id == request)
    })
    .await
}

pub async fn settle_form(shared: &Arc<Shared>, native: &str, form: &str) -> Result<()> {
    settle_matching(shared, |item| {
        item.native_session == native
            && matches!(&item.kind, NativeKind::Form { form_id, .. } if form_id == form)
    })
    .await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .remove(&(native.to_owned(), form.to_owned()));
    Ok(())
}

async fn settle_matching(
    shared: &Arc<Shared>,
    matches: impl Fn(&NativeInteraction) -> bool,
) -> Result<()> {
    let items = shared
        .interactions
        .lock()
        .await
        .associations
        .iter()
        .filter(|(_, item)| matches(item))
        .map(|(id, item)| (id.clone(), item.clone()))
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Ok(());
    }
    let service = shared.interaction_service()?;
    for (id, native) in items {
        service
            .settle(
                &native.session,
                &native.report_key,
                &native.digest,
                &format!("{}:native-settled", native.report_key),
                if native.deliverable {
                    "expired"
                } else {
                    "delivered"
                },
            )
            .await?;
        shared.interactions.lock().await.associations.remove(&id);
    }
    Ok(())
}

pub async fn expire_session(shared: &Arc<Shared>, native: &str) -> Result<()> {
    settle_matching(shared, |item| item.native_session == native).await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .retain(|(owner, _), _| owner != native);
    Ok(())
}

pub async fn expire_pontia_session(shared: &Arc<Shared>, session: &str) -> Result<()> {
    settle_matching(shared, |item| item.session == session).await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .retain(|_, form| form.session != session);
    Ok(())
}

pub async fn await_reconnect(shared: &Arc<Shared>) {
    let Ok(service) = shared.interaction_service() else {
        return;
    };
    let pending = shared
        .interactions
        .lock()
        .await
        .associations
        .iter()
        .filter(|(_, item)| item.deliverable)
        .map(|(id, item)| (item.session.clone(), id.clone()))
        .collect();
    service.await_reconnect(pending).await;
}

pub async fn reconcile(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
) -> Result<()> {
    let mut directories = HashSet::new();
    for item in events
        .store()
        .queries()
        .list_active_shutdown_sessions("opencode")
        .await?
    {
        if let Some(binding) = events
            .store()
            .bindings()
            .binding_for_session(&item.session_id)
            .await?
        {
            directories.insert(binding.launch_cwd);
        }
    }
    let mut seen_permissions = HashSet::new();
    let mut seen_forms = HashSet::new();
    for directory in directories {
        for value in client.permission_requests(&directory).await? {
            let request: PermissionRequest = serde_json::from_value(value.clone())?;
            seen_permissions.insert((request.session_id.clone(), request.id.clone()));
            observe_permission(events, shared, client, value).await?;
        }
        for value in client.forms(&directory).await? {
            let form: FormInfo = serde_json::from_value(value.clone())?;
            seen_forms.insert((form.session_id.clone(), form.id.clone()));
            observe_form(events, shared, client, value).await?;
        }
    }
    let missing = {
        let state = shared.interactions.lock().await;
        state
            .associations
            .values()
            .filter(|item| match &item.kind {
                NativeKind::Permission { request_id } => {
                    !seen_permissions.contains(&(item.native_session.clone(), request_id.clone()))
                }
                NativeKind::Form { form_id, .. } => {
                    !seen_forms.contains(&(item.native_session.clone(), form_id.clone()))
                }
            })
            .map(|item| match &item.kind {
                NativeKind::Permission { request_id } => {
                    (item.native_session.clone(), request_id.clone(), true)
                }
                NativeKind::Form { form_id, .. } => {
                    (item.native_session.clone(), form_id.clone(), false)
                }
            })
            .collect::<HashSet<_>>()
    };
    for (native, id, permission) in missing {
        if permission {
            settle_permission(shared, &native, &id).await?;
        } else {
            settle_form(shared, &native, &id).await?;
        }
    }
    Ok(())
}

async fn root_session(
    events: &EventIngestService,
    client: &api::Client,
    native: &str,
) -> Result<Option<(String, String)>> {
    let mut current = native.to_owned();
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current.clone()) {
            return Err(Error::Domain("OpenCode Session parent cycle".into()));
        }
        if let Some(session) = events
            .store()
            .queries()
            .non_exited_bound_session("opencode", &current)
            .await?
        {
            return Ok(Some((session, current)));
        }
        let Some(info) = client.session(&current).await? else {
            return Ok(None);
        };
        let Some(parent) = info["parentID"].as_str() else {
            return Ok(None);
        };
        current = parent.to_owned();
    }
}

async fn current_turn(events: &EventIngestService, session: &str) -> Result<Option<String>> {
    Ok(events
        .store()
        .queries()
        .get_session(session)
        .await?
        .and_then(|view| view.current_turn_id))
}
