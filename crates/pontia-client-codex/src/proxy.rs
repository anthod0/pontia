pub(crate) mod open;
pub(crate) mod peers;

use std::{
    collections::HashMap,
    io,
    os::unix::fs::{FileTypeExt, PermissionsExt},
    path::{Path, PathBuf},
};

use futures_util::{SinkExt, StreamExt};
use pontia_core::Result;
use serde_json::Value;
use tokio::{
    net::{UnixListener, UnixStream},
    sync::{mpsc, watch},
    task::JoinSet,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

use crate::runtime::{daemon::DaemonIdentity, protocol};

pub(crate) struct Observation {
    pub daemon: DaemonIdentity,
    pub event: ObservedEvent,
}

pub(crate) enum ObservedEvent {
    ThreadOpened {
        peer: pontia_runtime::ProcessFingerprint,
        runtime_id: String,
        operation: ThreadOperation,
        result: Box<Value>,
        params: Value,
        session_instructions: Option<Value>,
        reservation: Option<Box<open::Reservation>>,
    },
    ThreadUnsubscribed {
        thread: String,
        runtime_id: String,
    },
    ConnectionClosed(HashMap<String, String>),
    TurnStarted(String),
}

enum PendingRequest {
    Open(ThreadOperation, Value, Option<Box<open::Prepared>>),
    Unsubscribe(String),
}

pub(crate) fn unsubscribe_confirmed(result: &Value) -> bool {
    matches!(
        result["status"].as_str(),
        Some("unsubscribed" | "notSubscribed" | "notLoaded")
    )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ThreadOperation {
    Start,
    Resume,
    Fork,
}

pub(crate) fn socket_path(home: &Path) -> PathBuf {
    home.join("codex-proxy.sock")
}

pub(crate) struct Proxy {
    listener: UnixListener,
    owner_uid: u32,
    path: PathBuf,
}

impl Proxy {
    pub(crate) async fn bind(home: &Path) -> Result<Self> {
        pontia_core::private_fs::directory(home)?;
        let path = socket_path(home);
        if let Ok(metadata) = std::fs::symlink_metadata(&path) {
            if !metadata.file_type().is_socket() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Codex proxy path is not a socket",
                )
                .into());
            }
            match UnixStream::connect(&path).await {
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    std::fs::remove_file(&path)?;
                }
                Err(error) => return Err(error.into()),
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "Codex proxy is already listening",
                    )
                    .into());
                }
            }
        }
        let listener = UnixListener::bind(&path)?;
        let proxy = Self {
            listener,
            path,
            owner_uid: unsafe { libc::geteuid() },
        };
        std::fs::set_permissions(&proxy.path, std::fs::Permissions::from_mode(0o600))?;
        Ok(proxy)
    }

    pub(crate) async fn run(
        self,
        mut shutdown: watch::Receiver<bool>,
        upstream: impl Fn() -> Result<PathBuf>,
        observations: mpsc::Sender<Observation>,
        state: pontia_agent_control::ClientServiceContext,
    ) -> Result<()> {
        let mut connections = JoinSet::new();
        while !*shutdown.borrow() {
            tokio::select! {
                _ = shutdown.changed() => break,
                result = connections.join_next(), if !connections.is_empty() => {
                    match result.expect("nonempty connection set") {
                        Ok(Ok(())) => {},
                        Ok(Err(error)) => tracing::debug!(%error, "Codex proxy connection closed"),
                        Err(error) => tracing::warn!(%error, "Codex proxy connection task failed"),
                    }
                }
                accepted = self.listener.accept() => {
                    let (downstream, _) = accepted?;
                    if !downstream.peer_cred().is_ok_and(|peer| peer.uid() == self.owner_uid) {
                        continue;
                    }
                    let endpoint = upstream();
                    let observations = observations.clone();
                    let state = state.clone();
                    connections.spawn(async move {
                        relay(downstream, &endpoint?, observations, state).await
                    });
                }
            }
        }
        connections.shutdown().await;
        Ok(())
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "Could not remove Codex proxy socket");
        }
    }
}

async fn relay(
    downstream: UnixStream,
    upstream: &Path,
    observations: mpsc::Sender<Observation>,
    state: pontia_agent_control::ClientServiceContext,
) -> Result<()> {
    let peer = crate::runtime::daemon::peer_process(&downstream)?;
    let mut downstream = accept_async(downstream)
        .await
        .map_err(protocol::protocol_error)?;
    let mut upstream = protocol::open(upstream).await?;
    let daemon = DaemonIdentity::capture(upstream.get_ref())?;
    let mut pending = HashMap::<String, PendingRequest>::new();
    let mut runtimes = HashMap::<String, String>::new();
    let mut pending_starts =
        HashMap::<String, (ObservedEvent, tokio::sync::oneshot::Receiver<()>)>::new();
    enum PreparedFrame {
        Request(Message, String, Box<PendingRequest>),
        Input(Message),
        Response(Message),
    }
    let mut preparation = JoinSet::<Result<PreparedFrame>>::new();
    let mut attachments = HashMap::new();
    let mut bot_threads =
        HashMap::<String, (PathBuf, crate::service::interactions::FileChanges)>::new();
    let (close, mut closing) = watch::channel(false);
    let forward = async {
        loop {
            tokio::select! {
                completed = preparation.join_next(), if !preparation.is_empty() => {
                    match completed.unwrap().map_err(protocol::protocol_error)?? {
                        PreparedFrame::Request(frame, id, request) => {
                            pending.insert(id, *request);
                            upstream.send(frame).await.map_err(protocol::protocol_error)?;
                        }
                        PreparedFrame::Input(frame) => {
                            upstream.send(frame).await.map_err(protocol::protocol_error)?;
                        }
                        PreparedFrame::Response(frame) => {
                            downstream.send(frame).await.map_err(protocol::protocol_error)?;
                        }
                    }
                }
                frame = downstream.next() => {
                    let Some(frame) = frame else { break Ok(()) };
                    let frame = frame.map_err(protocol::protocol_error)?;
                    if let Message::Text(text) = &frame
                        && let Ok(mut value) = serde_json::from_str::<Value>(text)
                        && let Some(id) = value.get("id").filter(|id| id.is_string() || id.is_number()).cloned()
                    {
                        let operation = match value["method"].as_str() {
                            Some("thread/start") => Some(ThreadOperation::Start),
                            Some("thread/resume") => Some(ThreadOperation::Resume),
                            Some("thread/fork") => Some(ThreadOperation::Fork),
                            _ => None,
                        };
                        if let Some(operation) = operation {
                            let state = state.clone();
                            preparation.spawn(async move {
                                let source = value["params"].clone();
                                let prepared = open::prepare(&state, operation, &mut value["params"]).await?;
                                let pending = PendingRequest::Open(operation, source, prepared.map(Box::new));
                                Ok(PreparedFrame::Request(Message::text(value.to_string()), id.to_string(), Box::new(pending)))
                            });
                            continue;
                        } else if value["method"] == "turn/start"
                            && let Some(thread) = value["params"]["threadId"].as_str()
                            && let Some((event, ready)) = pending_starts.remove(thread) {
                            observations.send(Observation { daemon: daemon.clone(), event }).await
                                .map_err(|_| protocol::protocol_error("proxy observation stopped"))?;
                            preparation.spawn(async move {
                                ready.await.map_err(|_| protocol::protocol_error("Codex proxy Session binding failed"))?;
                                Ok(PreparedFrame::Input(frame))
                            });
                            continue;
                        } else if value["method"] == "turn/start"
                            && let Some((cwd, _)) = value["params"]["threadId"].as_str().and_then(|t| bot_threads.get(t)) {
                            value["params"]["cwd"] = serde_json::json!(cwd);
                            crate::service::instructions::apply_bot_turn_mode(&mut value["params"]);
                            upstream.send(Message::text(value.to_string())).await.map_err(protocol::protocol_error)?;
                            continue;
                        } else if value["method"] == "thread/unsubscribe"
                            && let Some(thread) = value["params"]["threadId"].as_str() {
                            pending.insert(id.to_string(), PendingRequest::Unsubscribe(thread.into()));
                        }
                    }
                    let closed = frame.is_close();
                    upstream.send(frame).await.map_err(protocol::protocol_error)?;
                    if closed { break Ok(()); }
                }
                frame = upstream.next() => {
                    let Some(frame) = frame else { break Ok(()) };
                    let frame = frame.map_err(protocol::protocol_error)?;
                    if let Message::Text(text) = &frame
                        && let Ok(value) = serde_json::from_str::<Value>(text)
                    {
                        if let Some((cwd, changes)) = value["params"]["threadId"].as_str().and_then(|t| bot_threads.get_mut(t))
                            && let Some(reply) = changes.proxy_reply(cwd, &value) {
                            upstream.send(Message::text(reply.to_string())).await.map_err(protocol::protocol_error)?;
                            continue;
                        }
                        let event = if value.get("method").is_none()
                            && let Some(id) = value.get("id")
                            && let Some(request) = pending.remove(&id.to_string())
                        {
                            match (request, value.get("result").filter(|_| value.get("error").is_none())) {
                                (PendingRequest::Open(operation, params, prepared), Some(result)) => {
                                    let Some(mut prepared) = prepared else {
                                        downstream.send(frame).await.map_err(protocol::protocol_error)?;
                                        continue;
                                    };
                                    if let Some(thread) = result["thread"]["id"].as_str() {
                                        if let Some(cwd) = prepared.bot_cwd.take() {
                                            bot_threads.insert(thread.into(), (cwd, Default::default()));
                                        }
                                        let runtime_id = runtimes.entry(thread.into()).or_insert_with(|| pontia_core::ids::new_runtime_id().to_string()).clone();
                                        let attachment = prepared.runtime.proxy_peers.attach(peers::Attachment {
                                            runtime_id: runtime_id.clone(), session: prepared.session.clone(), process: peer.clone(), close: close.clone(),
                                        });
                                        attachments.insert(thread.to_owned(), attachment);
                                        let (bound, ready) = tokio::sync::oneshot::channel();
                                        let reservation = Some(Box::new(open::Reservation { reserved_session_token: prepared.reserved_session_token.take(), session: prepared.session.clone(), close: close.clone(), bound }));
                                        let event = ObservedEvent::ThreadOpened { peer: peer.clone(), runtime_id, operation, result: Box::new(result.clone()), params,
                                            session_instructions: prepared.session_instructions.clone(), reservation };
                                        // Keep the reserved tool environment identity, but create the Session only on input.
                                        if operation == ThreadOperation::Start {
                                            pending_starts.insert(thread.into(), (event, ready));
                                            downstream.send(frame).await.map_err(protocol::protocol_error)?;
                                            continue;
                                        }
                                        observations.send(Observation { daemon: daemon.clone(), event }).await
                                            .map_err(|_| protocol::protocol_error("proxy observation stopped"))?;
                                        preparation.spawn(async move {
                                            if !prepared.bound {
                                                ready.await.map_err(|_| protocol::protocol_error("Codex proxy Session binding failed"))?;
                                            }
                                            drop(prepared); // Release the native identity reservation after binding.
                                            Ok(PreparedFrame::Response(frame))
                                        });
                                        continue;
                                    }
                                    None
                                }
                                (PendingRequest::Unsubscribe(thread), Some(result)) if unsubscribe_confirmed(result) => {
                                    attachments.remove(&thread);
                                    bot_threads.remove(&thread);
                                    pending_starts.remove(&thread);
                                    runtimes.get(&thread).map(|runtime_id| ObservedEvent::ThreadUnsubscribed { thread, runtime_id: runtime_id.clone() })
                                }
                                _ => None,
                            }
                        } else if value["method"] == "thread/archived" {
                            if let Some(thread) = value["params"]["threadId"].as_str() {
                                attachments.remove(thread);
                                bot_threads.remove(thread);
                            }
                            None
                        } else if value["method"] == "turn/started" {
                            value["params"]["threadId"].as_str().filter(|thread| attachments.contains_key(*thread)).map(|thread| ObservedEvent::TurnStarted(thread.into()))
                        } else { None };
                        if let Some(event) = event {
                            observations.send(Observation { daemon: daemon.clone(), event }).await
                                .map_err(|_| protocol::protocol_error("proxy observation stopped"))?;
                        }
                    }
                    let closed = frame.is_close();
                    downstream.send(frame).await.map_err(protocol::protocol_error)?;
                    if closed { break Ok(()); }
                }
            }
        }
    };
    let result = tokio::select! {
        biased;
        _ = closing.changed() => Ok(()),
        result = forward => result,
    };
    drop(preparation);
    drop(upstream);
    drop(downstream);
    drop(attachments);
    drop(closing);
    if !runtimes.is_empty() {
        observations
            .send(Observation {
                daemon,
                event: ObservedEvent::ConnectionClosed(runtimes),
            })
            .await
            .map_err(|_| protocol::protocol_error("proxy observation stopped"))?;
    }
    result
}

#[cfg(test)]
mod tests;
