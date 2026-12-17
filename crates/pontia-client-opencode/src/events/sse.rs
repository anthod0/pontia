use super::{EVENT_BUFFER, dispatch::process_event};
use crate::{api, shared::Shared};
use futures_util::StreamExt;
use pontia_agent_control::EventIngestService;
use pontia_core::{Error, Result};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{mpsc, watch};

pub(super) async fn pump_sse(
    response: reqwest::Response,
    sender: mpsc::Sender<Value>,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Error::Unavailable(error.to_string()))?;
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_sse_frame(&mut buffer)? {
            let Some(event) = decode_event(&frame)? else {
                continue;
            };
            sender
                .send(event)
                .await
                .map_err(|_| Error::Unavailable("OpenCode replay consumer stopped".into()))?;
        }
    }
    Ok(())
}

pub(super) async fn pump_event_sse(
    response: reqwest::Response,
    events: EventIngestService,
    shared: Arc<Shared>,
    client: api::Client,
    instance: String,
    processor_errors: mpsc::UnboundedSender<Error>,
    processing_started: watch::Receiver<bool>,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut sessions: HashMap<String, mpsc::Sender<Value>> = HashMap::new();
    let mut processors = tokio::task::JoinSet::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Error::Unavailable(error.to_string()))?;
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_sse_frame(&mut buffer)? {
            let Some(event) = decode_event(&frame)? else {
                continue;
            };
            let deleted = event["type"] == "session.deleted";
            let session = event["data"]["sessionID"]
                .as_str()
                .or_else(|| event["data"]["form"]["sessionID"].as_str())
                .or_else(|| {
                    event
                        .pointer("/durable/aggregateID")
                        .and_then(Value::as_str)
                })
                .unwrap_or("__service__")
                .to_owned();
            while let Some(result) = processors.try_join_next() {
                result.map_err(|error| Error::Unavailable(error.to_string()))?;
            }
            sessions.retain(|_, sender| !sender.is_closed());
            if !sessions.contains_key(&session) {
                let (sender, mut receiver) = mpsc::channel(EVENT_BUFFER);
                let events = events.clone();
                let shared = shared.clone();
                let client = client.clone();
                let instance = instance.clone();
                let processor_errors = processor_errors.clone();
                let mut processing_started = processing_started.clone();
                processors.spawn(async move {
                    while !*processing_started.borrow() {
                        if processing_started.changed().await.is_err() {
                            return;
                        }
                    }
                    while let Some(event) = receiver.recv().await {
                        if let Err(error) =
                            process_event(&events, &shared, &client, &instance, event).await
                        {
                            let _ = processor_errors.send(error);
                            return;
                        }
                    }
                });
                sessions.insert(session.clone(), sender);
            }
            let sender = sessions
                .get(&session)
                .expect("OpenCode event processor initialized");
            sender
                .try_send(event)
                .map_err(|_| Error::Unavailable("OpenCode event consumer fell behind".into()))?;
            if deleted {
                sessions.remove(&session);
            }
        }
    }
    // Finish accepted events before reconnecting against their durable cursors.
    drop(sessions);
    while let Some(result) = processors.join_next().await {
        result.map_err(|error| Error::Unavailable(error.to_string()))?;
    }
    Ok(())
}

fn decode_event(frame: &str) -> Result<Option<Value>> {
    let data = frame
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim_start)
        .collect::<Vec<_>>()
        .join("\n");
    if frame.lines().any(|line| {
        line.strip_prefix("event:")
            .is_some_and(|name| name.trim() == "error")
    }) {
        let data: Value = serde_json::from_str(&data).unwrap_or(Value::String(data));
        if matches!(data["type"].as_str(), Some("error" | "session.error"))
            && data.get("data").is_some()
        {
            return Ok(Some(data));
        }
        return Ok(Some(serde_json::json!({"type":"error","data":data})));
    }
    if data.is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&data)
        .map(Some)
        .map_err(|error| Error::Domain(format!("invalid OpenCode SSE event: {error}")))
}

fn take_sse_frame(buffer: &mut Vec<u8>) -> Result<Option<String>> {
    let lf = buffer
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|at| (at, 2));
    let crlf = buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| (at, 4));
    let Some((boundary, delimiter)) = (match (lf, crlf) {
        (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
        (Some(found), None) | (None, Some(found)) => Some(found),
        (None, None) => None,
    }) else {
        return Ok(None);
    };
    let bytes = buffer.drain(..boundary + delimiter).collect::<Vec<_>>();
    let frame = String::from_utf8(bytes)
        .map_err(|error| Error::Domain(format!("invalid UTF-8 in OpenCode SSE event: {error}")))?;
    Ok(Some(frame.replace("\r\n", "\n")))
}
