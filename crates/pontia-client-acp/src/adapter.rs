mod provision;
mod session_info;
mod session_lifecycle;
mod turn_control;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, OnceLock, atomic::AtomicBool},
};

use pontia_agent_control::{
    ClientControlStore, EventIngestService,
    client_contract::{
        AgentClientCapabilities, ClientExitMode, ClientExitOutcome, ClientInteractions,
        ClientOperation, ClientSession, ClientSessionDetails, DeliveryOperation, InputPayload,
        SessionCapabilityState, SessionCreationOption,
    },
    clients::ClientRegistration,
    control::InputReceipt,
    interactions::InteractionResponse,
    runtime::ControlTarget,
};
use pontia_core::{Error, Result};
use pontia_runtime::RuntimeStartRequest;
use tokio::sync::Mutex;

use crate::{
    AcpAgents,
    peer::{Peer, Peers},
    spec::SPEC,
};

const LOG_TARGET: &str = module_path!();

pub fn registration() -> ClientRegistration {
    register(AcpAgents::builtin(), None)
}

pub fn registration_with_relay(
    agents: AcpAgents,
    executable: std::path::PathBuf,
) -> ClientRegistration {
    register(agents, Some(executable))
}

fn register(agents: AcpAgents, relay_executable: Option<std::path::PathBuf>) -> ClientRegistration {
    let config = Arc::new(crate::configuration::AcpConfiguration::new(agents));
    let (reconnect, recovery) = tokio::sync::mpsc::unbounded_channel();
    let adapter = Arc::new(AcpAdapter {
        reconnect,
        recovery: Arc::new(Mutex::new(Some(recovery))),
        relay_executable,
        config: config.clone(),
        store: Arc::new(OnceLock::new()),
        root: Default::default(),
        connection_gate: Arc::default(),
        peers: Arc::new(Mutex::new(HashMap::new())),
        stopped: Arc::new(AtomicBool::new(false)),
        interactions: Arc::new(OnceLock::new()),
    });
    ClientRegistration {
        quota: Some(adapter.clone()),
        auth: Some(Arc::new(crate::auth::AcpAuth::new(config.clone()))),
        configuration: Some(config),
        interactions: Some(adapter.clone()),
        events: None,
        service: Some(adapter.clone()),
        instructions: Some(Arc::new(crate::instructions::InstructionsPolicy)),
        session: Some(adapter.clone()),
        prepare_on_input: false,
        spec: &SPEC,
        data: Some(adapter),
    }
}

pub(crate) struct RecoveryRequest {
    pub session: String,
    pub runtime: String,
    pub process: Option<pontia_runtime::ProcessFingerprint>,
    pub anchor: Option<usize>,
}

#[derive(Clone)]
pub(crate) struct AcpAdapter {
    pub(crate) reconnect: tokio::sync::mpsc::UnboundedSender<RecoveryRequest>,
    recovery: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<RecoveryRequest>>>>,
    pub(crate) config: Arc<crate::configuration::AcpConfiguration>,
    pub(crate) store: Arc<OnceLock<ClientControlStore>>,
    pub(crate) root: Arc<OnceLock<std::path::PathBuf>>,
    pub(crate) relay_executable: Option<std::path::PathBuf>,
    pub(crate) connection_gate: Arc<Mutex<()>>,
    pub(crate) peers: Peers,
    stopped: Arc<AtomicBool>,
    interactions: Arc<OnceLock<pontia_agent_control::interactions::InteractionService>>,
}

fn unavailable() -> Error {
    Error::Unavailable("ACP control connection is unavailable".into())
}

impl AcpAdapter {
    async fn peer(&self, session: &str) -> Result<Arc<Peer>> {
        self.peers
            .lock()
            .await
            .get(session)
            .cloned()
            .ok_or_else(unavailable)
    }
}

impl ClientSession for AcpAdapter {
    fn native_history(
        &self,
        _store: ClientControlStore,
        binding: pontia_agent_control::client_contract::raw_transcripts::AgentBindingResolveRequest,
    ) -> Option<Arc<dyn pontia_agent_control::client_contract::native_history::NativeHistory>> {
        Some(crate::history::native_history(self.clone(), binding))
    }

    fn creation_options(&self) -> ClientOperation<'_, Option<Vec<SessionCreationOption>>> {
        provision::creation_options(self)
    }

    fn provision<'a>(
        &'a self,
        events: EventIngestService,
        root: &'a Path,
        request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<pontia_runtime::RuntimeStartResult>> {
        provision::provision(self, events, root, request)
    }

    fn start_turn<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
        _turn: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        turn_control::start_turn(self, events, target, payload)
    }

    fn steer<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
    ) -> DeliveryOperation<'a, InputReceipt> {
        turn_control::steer(self, events, target, payload)
    }

    fn interrupt<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
    ) -> DeliveryOperation<'a> {
        turn_control::interrupt(self, events, target)
    }

    fn exit<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        mode: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        session_lifecycle::exit(self, events, target, mode)
    }

    fn compact<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        operation_id: &'a str,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let peer = self.peer(&target.session_id).await?;
            events.store().validate_target(target).await?;
            if target.instance()? != peer.runtime {
                return Err(unavailable());
            }
            let operation = operation_id.to_owned();
            tokio::spawn(async move { crate::compaction::request(&peer, operation).await })
                .await
                .map_err(|error| Error::ControlUnknown(error.to_string()))?
        })
    }

    fn set_reasoning_effort<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        reasoning_effort: &'a str,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let peer = self.peer(&target.session_id).await?;
            events.store().validate_target(target).await?;
            if target.instance()? != peer.runtime {
                return Err(unavailable());
            }
            crate::models::set_reasoning_effort(&peer, reasoning_effort).await
        })
    }

    fn capability_state<'a>(
        &'a self,
        _: ClientControlStore,
        session: &'a str,
        implementation: &'a AgentClientCapabilities,
    ) -> ClientOperation<'a, SessionCapabilityState> {
        session_info::capability_state(self, session, implementation)
    }

    fn available<'a>(
        &'a self,
        _store: ClientControlStore,
        session: &'a str,
    ) -> ClientOperation<'a, bool> {
        Box::pin(async move {
            let Ok(peer) = self.peer(session).await else {
                return Ok(false);
            };
            let state = peer.state.lock().await;
            Ok(state.available())
        })
    }

    fn details<'a>(
        &'a self,
        store: ClientControlStore,
        session: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        session_info::details(self, store, session)
    }

    fn resume<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
    ) -> ClientOperation<'a, ()> {
        session_lifecycle::resume(self, events, target)
    }
}

impl ClientInteractions for AcpAdapter {
    fn resolve<'a>(
        &'a self,
        _events: EventIngestService,
        session: &'a str,
        interaction: &'a str,
        response: &'a InteractionResponse,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let peer = self.peer(session).await?;
            crate::interactions::resolve(&peer, interaction, response.choice_option_key()?).await
        })
    }
}

#[cfg(test)]
mod tests;
