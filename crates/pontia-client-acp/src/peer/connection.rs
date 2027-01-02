use super::{
    LOG_TARGET, Peer, PeerIdentity, PeerOwner, SessionState, handlers, protocol_error,
    runtime_event,
};
use crate::{
    capabilities::Negotiated,
    history::HistoryIssue,
    transport::{Receipts, Relay},
};
use agent_client_protocol::{
    Agent, ByteStreams, JsonRpcRequest,
    v1::{
        ConnectionTo,
        schema::{CloseSessionRequest, RequestPermissionRequest, SessionId},
    },
};
use pontia_agent_control::PontiaEventType;
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Weak},
};
use tokio::sync::{oneshot, watch};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

impl Peer {
    pub async fn connect(
        app: &pontia_agent_control::ClientServiceContext,
        identity: PeerIdentity<'_>,
        cwd: &Path,
        relay: Arc<Relay>,
        requests: pontia_agent_control::ipc::rpc::Requests,
        context: Value,
        owner: PeerOwner,
    ) -> Result<Arc<Self>> {
        let PeerIdentity { session, runtime } = identity;
        let events = app.event_ingest_service();
        let interactions = app.interactions();
        let receipts = Receipts::new();
        let (native, forwarded) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(native);
        let (outgoing, incoming) = tokio::io::split(forwarded);
        let state = Arc::new(pontia_agent_control::ControlMutex::new(
            SessionState {
                current: true,
                ready: false,
                blocked: false,
                reconnect_needed: false,
                connection_error: None,
                native: None,
                capabilities: None,
                agent: owner.agent,
                negotiated: Negotiated::default(),
                system_prompt: None,
                load_meta: None,
                prompt_prefix: None,
                current_model: None,
                verified_model: None,
                config_options: Vec::new(),
                model_options_available: watch::channel(false).0,
                active: None,
                steering_receipts: Default::default(),
                interjections: HashMap::new(),
                promoted: None,
                closing: false,
                model_windows: Default::default(),
                checkpoints: Vec::new(),
                checkpoints_need_replay: false,
                compaction: None,
                permissions: HashMap::new(),
                history: Vec::new(),
                history_dirty: true,
                load_waiters: None,
                replay: None,
                history_error: Some(HistoryIssue::Pending("ACP history has not been loaded")),
                steering_history_pending: false,
                steered_inputs: None,
                cwd: cwd.to_path_buf(),
            },
            session,
            events.agent_events(),
        ));
        if !context.is_null() {
            crate::connection::restore(&events, session, &mut *state.lock().await, &context)
                .await?;
        }
        let recovered_request = state
            .lock()
            .await
            .active
            .as_ref()
            .map(|prompt| prompt.request_id.clone())
            .filter(|id| !id.is_null());
        let bridge_relay = relay.clone();
        let bridge_receipts = receipts.clone();
        let (ready, attached) = watch::channel(false);
        let associated = Arc::new(std::sync::OnceLock::<Weak<Peer>>::new());
        let bridge = tokio::spawn(crate::transport::bridge(
            bridge_relay,
            requests,
            bridge_receipts,
            (incoming, outgoing),
            associated.clone(),
            recovered_request,
            ready,
        ));
        let permission_peer = associated.clone();
        let recovered_peer = associated.clone();
        let (connected, connection) = oneshot::channel();
        let (stop, mut stopping) = watch::channel(false);
        let (done, completion) = watch::channel(false);
        let update_state = state.clone();
        let update_events = events.clone();
        let update_session = session.to_owned();
        let update_runtime = runtime.to_owned();
        let cleanup_relay = relay.clone();
        let task_runtime = runtime.to_owned();
        let task_state = state.clone();
        let task_receipts = receipts.clone();
        let session = session.to_owned();
        let permission_service = interactions.clone();
        let cleanup_service = interactions.clone();
        let permission_state = state.clone();
        let permission_runtime = runtime.to_owned();
        let permission_session = session.clone();
        let permission_relay = relay.clone();
        let permission_log_session = session.clone();
        let model_events = events.clone();
        let model_session = session.clone();
        let connection_state = state.clone();
        let shutdown = app.shutdown().subscribe();
        tokio::spawn(async move {
            {
                let io = agent_client_protocol::Client
                .v1()
                .on_receive_request(
                    async move |request: RequestPermissionRequest, responder, _cx| {
                        let key = crate::transport::frame_key(request.meta.as_ref());
                        if let Err(error) = crate::interactions::register(
                            &permission_service, &permission_session, &permission_runtime, &permission_relay.rpc, &permission_state, request, responder,
                        ).await {
                            tracing::warn!(target: LOG_TARGET, session=%permission_log_session, %error, "ACP permission registration failed");
                        }
                        if let Ok(key) = key && let Some(peer) = permission_peer.get().and_then(Weak::upgrade) {
                            peer.registering_permissions.lock().unwrap().remove(&key);
                        }
                        Ok(())
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_notification(
                    async move |message: agent_client_protocol::UntypedMessage, _cx| {
                        handlers::notification(
                            message,
                            &recovered_peer,
                            &update_events,
                            &update_session,
                            &update_runtime,
                            &update_state,
                        )
                        .await
                    },
                    agent_client_protocol::on_receive_notification!(),
                )
                .connect_with(
                    ByteStreams::new(writer.compat_write(), reader.compat()),
                    |cx: ConnectionTo<Agent>| async move {
                        let _ = connected.send(cx.clone());
                        cx.incoming_closed().await;
                        Ok(())
                    },
                );
                tokio::pin!(io);
                tokio::select! {
                    result = &mut io => {
                        if let Err(error) = result {
                            let error = protocol_error(error).to_string();
                            tracing::warn!(target: LOG_TARGET, %session, %error, "ACP connection ended");
                            connection_state.lock().await.connection_error = Some(error);
                        }
                    }
                    _ = stopping.changed() => {}
                }
            } // Drop in-flight handlers before cleanup takes their state lock.
            // Release write waiters before taking the state lock: a control operation
            // may hold that lock while awaiting a pipe flush.
            task_receipts.close();
            cleanup_relay.rpc.close();
            bridge.abort();
            let _ = bridge.await;
            let flush = {
                let state = task_state.lock().await;
                state.current && state.ready && !state.closing && state.replay.is_none()
            };
            if flush && let Some(writer) = events.timeline_cache_writer() {
                writer.flush(&session, None).await;
            }
            let (permissions, recover, closing, connection_error, prompt) = {
                let mut state = task_state.lock().await;
                let recover =
                    state.ready && !state.closing && (state.current || state.reconnect_needed);
                state.current = false;
                state.capabilities = None;
                state.steering_receipts.clear();
                let prompt = state.active.take();
                (
                    std::mem::take(&mut state.permissions),
                    recover,
                    state.closing,
                    state.connection_error.clone(),
                    prompt,
                )
            };
            let waiting = permissions
                .keys()
                .map(|id| (session.clone(), id.clone()))
                .collect();
            cleanup_service.await_reconnect(waiting).await;
            if let Some(output) = events.live_output() {
                output.discard_session(&session);
            }
            // A broken controller connection never implies process exit or authorizes a replacement.
            let mut exit = None;
            for _ in 0..25 {
                exit = pontia_runtime::process_exit(&cleanup_relay.process);
                if exit.is_some() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            let exited = exit.is_some()
                || cleanup_relay.process.observe() == pontia_runtime::ProcessObservation::Exited;
            let unexpected = recover
                && !*shutdown.borrow()
                && (!*stopping.borrow() || connection_error.is_some() || exited);
            let data =
                crate::failure::disconnected(exit.as_ref(), exited, connection_error.as_deref());
            let anchor = prompt.map(|p| p.history_end);
            if unexpected
                && exited
                && let Err(error) =
                    super::report_disconnect(&events, &session, &task_runtime, &data, anchor).await
            {
                tracing::warn!(target: LOG_TARGET, %session, %error, "ACP connection failure report failed");
            }
            if exited
                && let Err(error) =
                    crate::interactions::expire(&cleanup_service, &session, permissions, None).await
            {
                tracing::warn!(target: LOG_TARGET, %session,%error,"ACP permission cleanup failed");
            }
            if exited
                && let Err(error) = runtime_event(
                    &events,
                    &session,
                    &task_runtime,
                    PontiaEventType::RuntimeExited,
                    if unexpected {
                        data
                    } else {
                        json!({"reason":"peer_exited"})
                    },
                )
                .await
            {
                tracing::warn!(target: LOG_TARGET, %session, %error, "ACP runtime exit failed");
            }
            // A peer may exit before replying to session/close. Only a confirmed
            // process exit during that request can stand in for the lost receipt.
            if closing
                && exited
                && let Err(error) = runtime_event(
                    &events,
                    &session,
                    &task_runtime,
                    PontiaEventType::SessionExited,
                    json!({"reason":"acp_runtime_exited"}),
                )
                .await
            {
                tracing::warn!(target: LOG_TARGET, %session, %error, "ACP session exit failed");
            }
            if let Some(peers) = owner.peers.upgrade() {
                let mut peers = peers.lock().await;
                if peers
                    .get(&session)
                    .is_some_and(|peer| Arc::ptr_eq(&peer.state, &task_state))
                {
                    peers.remove(&session);
                }
            }
            done.send_replace(true);
            if unexpected {
                let _ = owner.reconnect.send(crate::adapter::RecoveryRequest {
                    session,
                    runtime: task_runtime,
                    process: Some(cleanup_relay.process.clone()),
                    anchor,
                });
            }
        });
        let connection = connection
            .await
            .map_err(|_| Error::ControlUnknown("ACP connection startup failed".into()))?;
        let peer = Arc::new(Self {
            policy: owner.policy,
            relay,
            attached,
            connection,
            state,
            receipts,
            interactions,
            registering_permissions: Default::default(),
            runtime: runtime.into(),
            stop,
            done: completion,
            events: model_events,
            session: model_session,
        });
        let _ = associated.set(Arc::downgrade(&peer));
        Ok(peer)
    }

    pub async fn call<R: JsonRpcRequest>(&self, request: R) -> Result<R::Response> {
        let sent = self.connection.send_request(request);
        let key = serde_json::to_string(sent.id())?;
        self.receipts.wait(key).await?;
        sent.block_task().await.map_err(protocol_error)
    }

    pub async fn close_session(&self, native: SessionId) -> Result<()> {
        if let Some(writer) = self.events.timeline_cache_writer() {
            writer.flush(&self.session, None).await;
        }
        let request = self
            .connection
            .prepare_request(CloseSessionRequest::new(native));
        let key = serde_json::to_string(request.id())?;
        let shared = self.state.clone();
        let (send, receive) = oneshot::channel();
        request
            .on_receiving_result(async move |result| {
                let mut state = shared.lock().await;
                // SDK transport errors are not a rejection from the Agent.
                state.closing = result.as_ref().is_err_and(|error| {
                    agent_client_protocol::is_incoming_transport_closed(error)
                        || agent_client_protocol::is_connection_terminated(error)
                });
                let result = result.map_err(protocol_error).and_then(|_| {
                    if state.current {
                        Ok(())
                    } else {
                        Err(Error::ControlUnknown(
                            "ACP close belongs to an invalid connection".into(),
                        ))
                    }
                });
                if result.is_ok() {
                    state.current = false;
                }
                state.refresh_capabilities();
                let _ = send.send(result);
                Ok(())
            })
            .map_err(protocol_error)?;
        self.receipts.wait(key).await?;
        receive
            .await
            .map_err(|_| Error::ControlUnknown("ACP close response was lost".into()))?
    }

    pub fn invalidate(&self, state: &mut SessionState, error: &Error) {
        // Native protocol failures fence execution; controller loss alone leaves it running.
        if !self.relay.rpc.is_closed()
            && let Err(error) =
                pontia_runtime::GenericRuntimeManager.terminate_process(&self.relay.process)
        {
            tracing::warn!(target: LOG_TARGET, session=%self.session, %error, "ACP protocol failure could not stop the process");
        }
        self.disconnect(state, error);
    }

    pub(super) fn disconnect(&self, state: &mut SessionState, error: &Error) {
        state.reconnect_needed = true;
        state.connection_error = Some(error.to_string());
        state.current = false;
        state.capabilities = None;
        self.stop.send_replace(true);
    }

    pub async fn stop(&self) {
        self.relay.rpc.close();
        self.stop.send_replace(true);
        let mut done = self.done.clone();
        while !*done.borrow_and_update() {
            if done.changed().await.is_err() {
                break;
            }
        }
    }
}
