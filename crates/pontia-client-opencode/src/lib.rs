pub mod api;
pub mod configuration;
pub mod install;
pub mod service;
pub mod setup;
mod spec;

use pontia_agent_control::{
    EventIngestService,
    client_contract::{
        ClientExitMode, ClientExitOutcome, ClientOperation, ClientSession, ClientSessionDetails,
        DeliveryError, DeliveryOperation, InputPayload,
    },
    clients::ClientRegistration,
    control::InputReceipt,
    runtime::ControlTarget,
};
use pontia_core::Error;
use pontia_runtime::RuntimeStartRequest;
use serde_json::json;
use std::{path::Path, sync::Arc};

pub use spec::{CAPABILITIES, SPEC};

pub fn registration() -> ClientRegistration {
    let health = service::ServiceHealth::default();
    let session = Arc::new(UnsupportedSession {
        health: health.clone(),
    });
    ClientRegistration {
        auth: None,
        configuration: Some(Arc::new(configuration::OpenCodeConfiguration)),
        interactions: None,
        events: None,
        service: Some(Arc::new(service::OpenCodeBackgroundService::new(health))),
        instructions: None,
        session: Some(session),
        prepare_on_input: true,
        spec: &SPEC,
        data: None,
    }
}

struct UnsupportedSession {
    health: service::ServiceHealth,
}

fn unsupported() -> Error {
    Error::Unsupported("OpenCode Session support is not available in this release".into())
}

impl ClientSession for UnsupportedSession {
    fn provision<'a>(
        &'a self,
        _events: EventIngestService,
        _root: &'a Path,
        _request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<pontia_runtime::RuntimeStartResult>> {
        Box::pin(async { Err(unsupported()) })
    }

    fn start_turn<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        _payload: &'a InputPayload,
        _turn: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        Box::pin(async { Err(DeliveryError::Unsupported(unsupported().to_string())) })
    }

    fn exit<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        _mode: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        Box::pin(async { Err(unsupported()) })
    }

    fn available<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, bool> {
        Box::pin(async { Ok(false) })
    }

    fn details<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        let unavailable_reason = self.health.unavailable_reason();
        Box::pin(async move {
            Ok(ClientSessionDetails {
                data: json!({"opencode": {"unavailable_reason": unavailable_reason}}),
            })
        })
    }
}
