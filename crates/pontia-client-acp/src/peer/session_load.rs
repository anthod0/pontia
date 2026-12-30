use super::{Peer, SessionState, protocol_error};
use crate::{capabilities::Negotiated, history::HistoryIssue};
use agent_client_protocol::{
    schema::ProtocolVersion,
    v1::schema::{
        ContentBlock, LoadSessionRequest, LoadSessionResponse, NewSessionRequest, SessionId,
        SystemPrompt, TextContent,
    },
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use tokio::sync::oneshot;

impl Negotiated {
    pub(crate) fn mcp_servers(
        self,
        servers: Vec<pontia_agent_control::mcp::ResolvedMcpServer>,
    ) -> Vec<agent_client_protocol::v1::schema::McpServer> {
        use agent_client_protocol::v1::schema::{
            EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerSse, McpServerStdio,
        };
        use pontia_agent_control::mcp::Transport;
        let mut result = Vec::new();
        for server in servers {
            let headers = || {
                server
                    .headers
                    .into_iter()
                    .map(|(name, value)| HttpHeader::new(name, value))
                    .collect()
            };
            let mapped = match server.transport {
                Transport::Stdio => {
                    let env = server
                        .env
                        .into_iter()
                        .map(|(name, value)| EnvVariable::new(name, value))
                        .collect();
                    McpServer::Stdio(
                        McpServerStdio::new(server.name, server.command.unwrap())
                            .args(server.args)
                            .env(env),
                    )
                }
                Transport::Http if self.mcp_http => McpServer::Http(
                    McpServerHttp::new(server.name, server.url.unwrap()).headers(headers()),
                ),
                Transport::Sse if self.mcp_sse => McpServer::Sse(
                    McpServerSse::new(server.name, server.url.unwrap()).headers(headers()),
                ),
                _ => {
                    tracing::warn!(server=%server.name, "Skipping MCP transport not advertised by ACP Agent");
                    continue;
                }
            };
            result.push(mapped);
        }
        result
    }
}

impl SessionState {
    pub fn needs_history_load(&self) -> bool {
        self.history_dirty
            || self.history_error.is_some()
            || self.checkpoints_need_replay
            || self.steering_history_pending
            || !self.interjections.is_empty()
    }

    fn finish_load(
        &mut self,
        result: std::result::Result<LoadSessionResponse, agent_client_protocol::Error>,
    ) -> Result<()> {
        if !self.current {
            Err(crate::history::unavailable())
        } else {
            let mut replay = self.replay.take().unwrap_or_default();
            replay.finish(self.prompt_prefix.as_deref());
            let result = match result {
                Ok(response) => {
                    if let Some(options) = response.config_options {
                        crate::models::replace(self, options);
                    }
                    Ok(())
                }
                Err(error) => Err(protocol_error(error)),
            };
            if let Err(error) = result {
                self.history_error = Some(HistoryIssue::LoadFailed(format!(
                    "ACP session/load failed: {error}"
                )));
            } else if self.history_error.is_none() {
                self.history_error = self.validate_history(&mut replay.messages).err();
            }
            let result = if let Some(issue) = self.history_error.clone() {
                Err(issue.into())
            } else {
                self.history_dirty = false;
                self.steering_history_pending = false;
                self.steered_inputs = None;
                self.history = replay.messages;
                self.checkpoints = replay.checkpoints;
                self.checkpoints_need_replay = false;
                Ok(())
            };
            self.refresh_capabilities();
            result
        }
    }

    fn validate_history(
        &self,
        replay: &mut [crate::history::Message],
    ) -> std::result::Result<(), HistoryIssue> {
        let (text_history, mut text_replay);
        let (history, replay) = if self.agent.vendor.unpositioned_tools {
            text_history = crate::history::without_tools(&self.history);
            text_replay = crate::history::without_tools(replay);
            (text_history.as_slice(), text_replay.as_mut_slice())
        } else {
            (self.history.as_slice(), replay)
        };
        let replay = crate::history::align_tools(history, replay);
        let start = self.steered_inputs.as_ref().map(|(offset, _)| *offset);
        let mismatch = |reason: &str,
                        index: usize,
                        role: &str,
                        expected: &[u8],
                        actual: Option<(&str, &str)>| {
            let loaded = actual.map_or("", |(_, text)| text);
            let offset = expected
                .iter()
                .zip(loaded.as_bytes())
                .take_while(|(a, b)| a == b)
                .count();
            tracing::warn!(reason, ?start, index, expected_role = role, actual_role = ?actual.map(|(role,_)| role),
                expected_bytes = expected.len(), actual_bytes = loaded.len(), offset, "ACP replay history mismatch");
            Err(HistoryIssue::Invalid(format!(
                "ACP replay history mismatch at index {index}: {reason}, expected {role}, got {}, byte offset {offset}",
                actual.map_or("missing", |(role, _)| role)
            )))
        };
        let mut user_bytes = 0;
        for (index, known) in history.iter().enumerate() {
            if known
                .prompt
                .is_some_and(|i| self.interjections.values().any(|v| v.prompt == i))
            {
                break;
            }
            let loaded = replay.get(index);
            let actual = loaded.map(|m| (m.role, m.text.as_str()));
            let Some(loaded) = loaded.filter(|m| m.role == known.role) else {
                return mismatch(
                    "missing or changed role",
                    index,
                    known.role,
                    known.text.as_bytes(),
                    actual,
                );
            };
            if known.role == "user" {
                let before = user_bytes;
                user_bytes += known.text.len();
                if let Some((start, inputs)) = &self.steered_inputs
                    && user_bytes > *start
                {
                    // Adjacent user messages may share this run. Include its historical
                    // prefix so the boundary cannot hide edits before the current Turn.
                    if loaded.text.len() <= start - before {
                        return mismatch(
                            "shifted turn boundary",
                            index,
                            "user",
                            known.text.as_bytes(),
                            actual,
                        );
                    }
                    let expected = format!("{}{inputs}", known.text);
                    let mut remaining = expected.as_bytes();
                    for (i, message) in replay.iter().enumerate().skip(index) {
                        if message.role != "user" {
                            continue;
                        }
                        let Some(rest) = remaining.strip_prefix(message.text.as_bytes()) else {
                            return mismatch(
                                "steered user stream",
                                i,
                                "user",
                                remaining,
                                Some(("user", &message.text)),
                            );
                        };
                        remaining = rest;
                    }
                    if remaining.is_empty() {
                        return Ok(());
                    }
                    return mismatch(
                        "missing steered input",
                        replay.len(),
                        "user",
                        remaining,
                        None,
                    );
                }
            }
            if known.tool_id() != loaded.tool_id() {
                return mismatch("tool ID", index, known.role, known.text.as_bytes(), actual);
            }
            if let Some((_, Some(status))) = &known.tool
                && matches!(status.as_str(), "completed" | "error")
                && known.tool != loaded.tool
            {
                return mismatch(
                    "tool status",
                    index,
                    known.role,
                    known.text.as_bytes(),
                    actual,
                );
            }
            if known.raw_input != loaded.raw_input
                || known.tool_name != loaded.tool_name
                || known.managed_tool_use != loaded.managed_tool_use
            {
                return mismatch(
                    "tool content",
                    index,
                    known.role,
                    known.text.as_bytes(),
                    actual,
                );
            }
            if loaded.text == known.text
                || ((known.role == "assistant"
                    || self.steering_history_pending && known.role == "user")
                    && index + 1 == history.len()
                    && loaded.text.starts_with(&known.text))
            {
                continue;
            }
            return mismatch(
                "history text",
                index,
                known.role,
                known.text.as_bytes(),
                actual,
            );
        }
        if start.is_some() {
            return mismatch("missing turn boundary", history.len(), "user", &[], None);
        }
        Ok(())
    }
}

impl Peer {
    async fn mcp_servers(&self) -> Vec<agent_client_protocol::v1::schema::McpServer> {
        let agent = self.state.lock().await.agent.id.clone();
        let servers = self
            .events
            .store()
            .session_mcp_servers_for_agent(&self.session, Some(&agent))
            .await;
        self.state.lock().await.negotiated.mcp_servers(servers)
    }

    pub async fn initialize(
        self: &Arc<Self>,
        cwd: &Path,
        existing: Option<&str>,
        binding_metadata: Option<&Value>,
        new_session_instructions_meta_key: Option<&str>,
        model: Option<&str>,
    ) -> Result<(SessionId, Value)> {
        let initialize_request = self.state.lock().await.agent.initialize_request();
        let initialize = self.call(initialize_request).await?;
        if initialize.protocol_version != ProtocolVersion::V1 {
            return Err(Error::Unsupported(
                "ACP peer did not negotiate protocol v1".into(),
            ));
        }
        let vendor = {
            let mut state = self.state.lock().await;
            state.negotiated = Negotiated::from_initialize(&initialize, &state.agent)?;
            state.agent.vendor
        };
        if let Some(steering) = vendor.steering {
            let supported = (steering.supported)(self, &initialize)
                .await
                .unwrap_or(false);
            self.state.lock().await.negotiated.vendor_steer = supported;
        }
        let instructions = self
            .events
            .store()
            .instructions()
            .session_instructions(&self.session)
            .await?
            .map(serde_json::from_value::<crate::instructions::Instructions>)
            .transpose()?
            .unwrap_or_default();
        let supported = initialize
            .agent_capabilities
            .session_capabilities
            .system_prompt
            .is_some();
        // Keep the bound instruction format even if a later initialize advertises new capabilities.
        let meta_key = match binding_metadata {
            Some(binding) => binding["new_session_instructions_meta_key"].as_str(),
            None if !supported => crate::instructions::creation_meta_key(
                initialize.agent_capabilities.meta.as_ref(),
                new_session_instructions_meta_key,
            ),
            None => None,
        };
        let first_prompt = binding_metadata.map_or(
            vendor.first_prompt && !supported && meta_key.is_none(),
            |binding| binding["first_prompt_instructions"] == true,
        );
        let inject = match binding_metadata {
            Some(binding) => binding["system_prompt_injected"] == true,
            None => {
                instructions.system_prompt.is_some()
                    && (supported || meta_key.is_some() || first_prompt || instructions.required)
            }
        };
        let prompt_prefix = instructions
            .system_prompt
            .as_deref()
            .filter(|_| first_prompt && inject)
            .map(crate::instructions::prompt_prefix);
        let (system_prompt, new_session_meta) = if inject {
            let text = instructions.system_prompt.ok_or_else(|| {
                Error::StateConflict("ACP Session is missing its bound instructions".into())
            })?;
            match meta_key {
                Some(key) => (None, Some(crate::instructions::prompt_meta(key, text))),
                None if supported => (
                    Some(SystemPrompt::new(vec![ContentBlock::Text(TextContent::new(text))])),
                    None,
                ),
                None if first_prompt => (None, None),
                None => return Err(Error::Unsupported(
                    "ACP Agent lacks sessionCapabilities.systemPrompt; create a Session without system_instructions".into(),
                )),
            }
        } else {
            (None, None)
        };
        {
            let mut state = self.state.lock().await;
            state.system_prompt = system_prompt.clone();
            state.prompt_prefix = prompt_prefix;
            // The peer rebuilds its custom agent on load, including the appended prompt.
            let mut load_meta = self.policy.meta.clone();
            if meta_key
                .and_then(crate::instructions::load_prompt)
                .is_some()
                && let Some(meta) = &new_session_meta
            {
                load_meta.extend(meta.clone());
            }
            state.load_meta = Some(load_meta);
        }
        let native = match existing {
            Some(id) => SessionId::new(id.to_owned()),
            None => {
                let mut request = NewSessionRequest::new(cwd.to_path_buf());
                request.mcp_servers = self.mcp_servers().await;
                request.system_prompt = system_prompt;
                let mut meta = self.policy.meta.clone();
                meta.extend(new_session_meta.into_iter().flatten());
                if let Some(profile) = self.policy.profile {
                    let selected = profile.check_model(self, model).await?;
                    meta.insert(profile.startup_model_key.into(), json!(selected));
                }
                request.meta = (!meta.is_empty()).then_some(meta);
                let has_mcp = !request.mcp_servers.is_empty();
                let response = self.call(request).await.map_err(|error| {
                    if has_mcp {
                        Error::ControlUnknown(
                            "ACP session/new with MCP configuration failed".into(),
                        )
                    } else {
                        error
                    }
                })?;
                if let Some(profile) = self.policy.profile {
                    profile.verify(self, &response.session_id).await?;
                }
                if let Some(options) = response.config_options {
                    crate::models::replace(&mut *self.state.lock().await, options);
                }
                response.session_id
            }
        };
        if native.to_string().is_empty() {
            return Err(Error::Domain(
                "ACP session/new returned an empty sessionId".into(),
            ));
        }
        let mut metadata = if let Some(info) = initialize.agent_info {
            let mut info = serde_json::to_value(info)?;
            info.as_object_mut()
                .expect("implementation is an object")
                .entry("title")
                .or_insert(Value::Null);
            json!({"agent_info":info})
        } else {
            json!({})
        };
        metadata["system_prompt_injected"] = json!(inject);
        if inject && first_prompt {
            metadata["first_prompt_instructions"] = json!(true);
        }
        if inject && let Some(key) = meta_key {
            metadata["new_session_instructions_meta_key"] = json!(key);
        }
        {
            let mut state = self.state.lock().await;
            if !state.current {
                return Err(crate::history::unavailable());
            }
            state.native = Some(native.clone());
        }
        self.load().await?;
        Ok((native, metadata))
    }

    pub async fn load(self: &Arc<Self>) -> Result<()> {
        let (native, cwd, system_prompt, meta, waiters) = {
            let mut state = self.state.lock().await;
            if !state.current || state.closing {
                return Err(crate::history::pending(
                    "Waiting for ACP session transition",
                ));
            }
            if let Some(waiters) = state
                .load_waiters
                .as_ref()
                .and_then(|flight| flight.upgrade())
            {
                let mut result = waiters.subscribe();
                drop(waiters);
                drop(state);
                return result
                    .recv()
                    .await
                    .map_err(|_| {
                        Error::ControlUnknown("ACP replay ended without a response".into())
                    })?
                    .map_err(|(code, message)| Error::Conflict { code, message });
            }
            if state.active.is_some()
                || state.promoted.is_some()
                || state.compaction.is_some()
                || !state.needs_history_load()
            {
                return Ok(());
            }
            let native = state
                .native
                .clone()
                .ok_or_else(crate::history::unavailable)?;
            // A reattached relay can have an in-flight setup when it connects. Resolve its
            // bound prompt on the first load, after the binding has been recorded.
            let meta = match &state.load_meta {
                Some(meta) => meta.clone(),
                None => {
                    let store = self.events.store();
                    let binding = store
                        .bindings()
                        .binding_for_session(&self.session)
                        .await?
                        .ok_or_else(crate::history::unavailable)?;
                    let mut meta = self.policy.meta.clone();
                    crate::instructions::restore_load_meta(
                        &mut meta,
                        &binding.metadata,
                        &store,
                        &self.session,
                    )
                    .await?;
                    state.load_meta = Some(meta.clone());
                    meta
                }
            };
            let waiters = tokio::sync::broadcast::channel(1).0;
            state.load_waiters = Some(waiters.downgrade());
            state.replay = Some(Default::default());
            state.history_error = None;
            state.refresh_capabilities();
            (
                native,
                state.cwd.clone(),
                state.system_prompt.clone(),
                meta,
                waiters,
            )
        };
        let mut load = LoadSessionRequest::new(native.clone(), cwd);
        load.meta = (!meta.is_empty()).then_some(meta);
        load.system_prompt = system_prompt;
        load.mcp_servers = self.mcp_servers().await;
        let has_mcp = !load.mcp_servers.is_empty();
        let request = self.connection.prepare_request(load);
        let key = serde_json::to_string(request.id())?;
        let shared = self.state.clone();
        let peer = self.clone();
        let (send, receive) = oneshot::channel();
        // Completion belongs to the connection, not to the HTTP/read future.
        // Dropping a reader cannot strand replay or let late history become live output.
        let verify = self.policy.profile.is_some();
        request
            .on_receiving_result(async move |result| {
                let complete = async move {
                    if result.is_ok()
                        && let Some(profile) = peer.policy.profile
                        && let Err(error) = profile.verify(&peer, &native).await
                    {
                        {
                            let mut state = shared.lock().await;
                            state.current = false;
                            state.refresh_capabilities();
                        }
                        let _ =
                            waiters.send(Err(("timeline_history_load_failed", error.to_string())));
                        drop(waiters);
                        let _ = send.send(Err(error));
                        let _ = peer.terminate().await;
                        return;
                    }
                    let mut state = shared.lock().await;
                    let result = result.map_err(|error| {
                        if has_mcp {
                            agent_client_protocol::Error::internal_error()
                        } else {
                            error
                        }
                    });
                    let mut result = state.finish_load(result);
                    if result.is_ok() && !state.interjections.is_empty() {
                        result = peer.reconcile_interjections(&mut state).await;
                    }
                    state.load_waiters = None;
                    let shared = result.as_ref().map(|_| ()).map_err(|error| match error {
                        Error::Conflict { code, message } => (*code, message.clone()),
                        error => ("timeline_source_retryable", error.to_string()),
                    });
                    let _ = waiters.send(shared);
                    let loaded = result.is_ok();
                    drop(state);
                    let _ = send.send(result);
                    if loaded && let Some(writer) = peer.events.timeline_cache_writer() {
                        tokio::spawn(async move { writer.flush(&peer.session, None).await });
                    }
                };
                // Verification sends another request on this connection. Let its reader
                // dispatch that response while replay keeps new prompts fenced.
                if verify {
                    tokio::spawn(complete);
                } else {
                    complete.await;
                }
                Ok(())
            })
            .map_err(protocol_error)?;
        self.receipts.wait(key).await?;
        receive
            .await
            .map_err(|_| Error::ControlUnknown("ACP history response was lost".into()))?
    }
}
