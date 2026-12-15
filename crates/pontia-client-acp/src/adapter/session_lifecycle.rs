use std::sync::{Arc, atomic::Ordering};

use pontia_agent_control::{
    ClientServiceContext, EventIngestService, PontiaEventType,
    client_contract::{
        ClientExitMode, ClientExitOutcome, ClientOperation, ClientService, ClientServicePhase,
        ClientSession,
    },
    queries::SessionRuntimeRecord,
    runtime::ControlTarget,
};
use pontia_core::{Error, Result};
use pontia_runtime::{ProcessFingerprint, ProcessObservation, RuntimeStartRequest};
use serde_json::json;

use super::{AcpAdapter, unavailable};
use crate::peer;

pub(super) fn exit<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    target: &'a ControlTarget,
    mode: ClientExitMode,
) -> ClientOperation<'a, ClientExitOutcome> {
    Box::pin(async move {
        let peer = match adapter.peer(&target.session_id).await {
            Ok(peer) => peer,
            Err(error) => {
                events.store().validate_target(target).await?;
                let runtime = target.instance()?;
                if let Some(runtime) = events.store().queries().session_runtime(runtime).await?
                    && confirm_runtime_exit(&events, &runtime).await?
                {
                    return Ok(ClientExitOutcome::Confirmed {
                        reason: "acp_runtime_exited".into(),
                    });
                }
                return Err(error);
            }
        };
        if mode == ClientExitMode::IfIdle {
            let needs_replay = {
                let state = peer.state.lock().await;
                state.active.is_none()
                    && state.promoted.is_none()
                    && !state.interjections.is_empty()
            };
            if needs_replay {
                peer.load().await?;
            }
        }
        let native = {
            let mut state = peer.state.lock().await;
            events.store().validate_target(target).await?;
            if !state.current || state.closing {
                return Err(unavailable());
            }
            if mode == ClientExitMode::IfIdle
                && (state.active.is_some()
                    || state.promoted.is_some()
                    || !state.interjections.is_empty()
                    || state.compaction.is_some()
                    || !state.permissions.is_empty()
                    || state.replay.is_some())
            {
                return Ok(ClientExitOutcome::Busy);
            }
            if !state.ready || state.replay.is_some() {
                return Err(unavailable());
            }
            state.closing = true;
            state.refresh_capabilities();
            state.native.clone().ok_or_else(unavailable)?
        };
        let session = target.session_id.clone();
        let close = tokio::spawn(async move {
            peer.close_session(native).await?;
            let exit_key = format!("acp:close:{}", pontia_core::ids::new_event_id());
            peer.terminate().await?;
            peer::fact(
                &events,
                &session,
                &peer.runtime,
                None,
                pontia_core::domain::EventType::SessionExited,
                exit_key,
                json!({"reason":"acp_session_closed"}),
            )
            .await?;
            Ok(ClientExitOutcome::Requested)
        });
        // Dropping the caller must not cancel a close after we fenced the peer.
        let result = if mode == ClientExitMode::Unconditional {
            close.await
        } else {
            tokio::time::timeout(std::time::Duration::from_secs(30), close)
                .await
                .map_err(|_| Error::ControlUnknown("ACP Session close receipt timed out".into()))?
        };
        result.map_err(|error| {
            Error::ControlUnknown(format!("ACP Session close unconfirmed: {error}"))
        })?
    })
}

pub(super) fn resume<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    target: &'a ControlTarget,
) -> ClientOperation<'a, ()> {
    Box::pin(async move {
        let store = events.store();
        store.validate_target(target).await?;
        let queries = store.queries();
        let settings = queries
            .session_launch_settings(&target.session_id)
            .await?
            .ok_or_else(pontia_core::Error::missing_record)?;
        adapter
            .provision(
                events,
                adapter.root.get().ok_or_else(unavailable)?,
                RuntimeStartRequest {
                    reasoning_effort: settings.reasoning_effort,
                    launch_mode: Default::default(),
                    mode: queries.session_mode(&target.session_id).await?,
                    model: settings.model,
                    session_id: target.session_id.clone(),
                    runtime_id: target.runtime_id.clone(),
                    client_type: "acp".into(),
                    workspace: None,
                    workspace_name: None,
                    handle: None,
                    start_command: None,
                    environment: queries.runtime_environment(&target.session_id).await?,
                },
            )
            .await?;
        Ok(())
    })
}

async fn confirm_runtime_exit(
    events: &EventIngestService,
    runtime: &SessionRuntimeRecord,
) -> Result<bool> {
    if runtime.state == "exited" {
        return Ok(true);
    }
    let Some(fingerprint) = runtime.process_fingerprint.as_deref() else {
        return Ok(false);
    };
    let Ok(process) = serde_json::from_str::<ProcessFingerprint>(fingerprint) else {
        return Ok(false);
    };
    if process.observe() != ProcessObservation::Exited {
        return Ok(false);
    }
    peer::runtime_event(
        events,
        &runtime.session_id,
        &runtime.runtime_id,
        PontiaEventType::RuntimeExited,
        json!({"reason":"peer_exited","process_fingerprint":fingerprint}),
    )
    .await?;
    Ok(true)
}

impl AcpAdapter {
    async fn recover_session(
        &self,
        state: &ClientServiceContext,
        session: &str,
        runtime: &str,
    ) -> Result<()> {
        let events = state.event_ingest_service();
        let result = async {
            let _launch = pontia_runtime::launch_lock::launch(state.pontia_home())?;
            let target = state.resolve_target(session, Some(runtime)).await?;
            peer::runtime_event(
                &events,
                session,
                runtime,
                PontiaEventType::SessionResuming,
                json!({}),
            )
            .await?;
            self.resume(events.clone(), &target).await
        }
        .await;
        if let Err(error) = result {
            let failure = pontia_core::domain::FailureInfo::from_message(&error.to_string());
            peer::runtime_event(
                &events,
                session,
                runtime,
                PontiaEventType::SessionError,
                json!({"reason":"acp_recovery_failed","failure":failure}),
            )
            .await?;
        }
        Ok(())
    }

    async fn retire_sessions_with_exited_runtimes(
        &self,
        state: &ClientServiceContext,
    ) -> Result<()> {
        let queries = state.queries();
        let events = state.event_ingest_service();
        for session in queries.list_sessions_by_client("acp", &[], None).await? {
            let view = queries
                .get_session(&session)
                .await?
                .ok_or_else(pontia_core::Error::missing_record)?;
            if matches!(view.state.as_str(), "exited" | "error") {
                continue;
            }
            let runtimes = queries.session_runtimes(&session).await?;
            let [runtime] = runtimes.as_slice() else {
                continue;
            };
            if self.peers.lock().await.contains_key(&session)
                || !confirm_runtime_exit(&events, runtime).await?
            {
                continue;
            }
            let exit = runtime
                .process_fingerprint
                .as_deref()
                .and_then(|fingerprint| serde_json::from_str(fingerprint).ok())
                .and_then(|process| pontia_runtime::process_exit(&process));
            let data = crate::failure::disconnected(exit.as_ref(), true, None);
            peer::report_disconnect(&events, &session, &runtime.runtime_id, &data, None).await?;
        }
        Ok(())
    }
}

impl ClientService for AcpAdapter {
    fn uses_control_socket(&self) -> bool {
        true
    }
    fn connect(
        &self,
        state: ClientServiceContext,
        process_id: Option<u32>,
        rpc: Arc<pontia_agent_control::ipc::rpc::RpcPeer>,
        first: pontia_agent_control::ipc::rpc::RpcRequest,
        requests: pontia_agent_control::ipc::rpc::Requests,
    ) -> ClientOperation<'_, ()> {
        Box::pin(self.attach(state, process_id, rpc, first, requests))
    }
    fn phase(&self) -> ClientServicePhase {
        ClientServicePhase::Transport
    }
    fn start<'a>(
        &'a self,
        state: ClientServiceContext,
    ) -> ClientOperation<'a, Option<tokio::task::JoinHandle<Result<()>>>> {
        Box::pin(async move {
            let root = std::path::absolute(state.pontia_home())?;
            self.root
                .set(root)
                .map_err(|_| Error::StateConflict("ACP service already started".into()))?;
            let _ = self.interactions.set(state.interactions());
            let _ = self.store.set(state.store());
            self.retire_sessions_with_exited_runtimes(&state).await?;
            let adapter = self.clone();
            let mut shutdown = state.shutdown().subscribe();
            let mut recovery = self.recovery.lock().await.take().ok_or_else(unavailable)?;
            Ok(Some(tokio::spawn(async move {
                let mut recoveries = tokio::task::JoinSet::new();
                loop {
                    tokio::select! {
                        _ = shutdown.wait_for(|stop| *stop) => break,
                        session = recovery.recv() => {
                            let Some(super::RecoveryRequest {session, runtime}) = session else { break; };
                            let adapter = adapter.clone();
                            let state = state.clone();
                            recoveries.spawn(async move {
                                if let Err(error) = adapter.recover_session(&state, &session, &runtime).await {
                                    tracing::warn!(target: super::LOG_TARGET, %session, %error, "ACP recovery failure report failed");
                                }
                            });
                        }
                        _ = recoveries.join_next(), if !recoveries.is_empty() => {}
                    }
                }
                recoveries.abort_all();
                while recoveries.join_next().await.is_some() {}
                adapter.stopped.store(true, Ordering::Release);
                let peers: Vec<_> = adapter
                    .peers
                    .lock()
                    .await
                    .drain()
                    .map(|(_, peer)| peer)
                    .collect();
                for peer in &peers {
                    peer.relay.rpc.close();
                    peer.stop.send_replace(true);
                }
                for peer in peers {
                    peer.stop().await;
                }
                adapter.retire_sessions_with_exited_runtimes(&state).await?;
                Ok(())
            })))
        })
    }
}
