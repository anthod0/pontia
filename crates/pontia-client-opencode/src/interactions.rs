mod fields;
mod forms;
mod lifecycle;
mod permission;
mod response;

pub use forms::observe_form;
pub use lifecycle::{
    await_reconnect, expire_pontia_session, expire_session, reconcile, settle_form,
    settle_permission,
};
pub use permission::observe_permission;

use crate::{api, shared::Shared};
use fields::FormField;
use pontia_agent_control::{
    EventIngestService,
    client_contract::{ClientInteractions, ClientOperation},
    interactions::InteractionResponse,
};
use pontia_core::{Error, Result};
use response::resolve;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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
