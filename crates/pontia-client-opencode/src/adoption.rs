use crate::{api, shared::Shared};
use pontia_agent_control::{
    EventIngestService, PontiaEvent, PontiaEventSource, PontiaEventType,
    sessions::{NativeSessionIdentity, NativeSubscription},
};
use pontia_core::{Error, LaunchMode, Result, domain::EventType};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct ForkAdoption<'a> {
    pub parent_native: &'a str,
    pub parent_session: &'a str,
    pub turn_id: Option<&'a str>,
    pub boundary: Option<&'a str>,
    pub pontia_created: bool,
}

pub async fn adopt(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    instance: &str,
    native: &str,
    supplied: Option<Value>,
    fork: ForkAdoption<'_>,
) -> Result<Option<String>> {
    let _operation = shared.lock_session(native).await;
    adopt_locked(events, client, instance, native, supplied, fork).await
}

pub(crate) async fn adopt_locked(
    events: &EventIngestService,
    client: &api::Client,
    instance: &str,
    native: &str,
    supplied: Option<Value>,
    fork: ForkAdoption<'_>,
) -> Result<Option<String>> {
    if let Some(binding) = events
        .store()
        .bindings()
        .binding_for_client_session("opencode", native)
        .await?
    {
        finalize_fork(events, client, &binding.session_id, native, fork).await?;
        return Ok(Some(binding.session_id));
    }
    let info = match supplied {
        Some(info) => info,
        None => match client.session(native).await? {
            Some(info) => info,
            None => return Ok(None),
        },
    };
    if !info["time"]["archived"].is_null() {
        return Ok(None);
    }
    let Some(cwd) = info["location"]["directory"].as_str() else {
        return Err(Error::Domain(
            "OpenCode Session has no launch directory".into(),
        ));
    };
    let runtime_environment = if fork.pontia_created {
        events
            .store()
            .queries()
            .runtime_environment(fork.parent_session)
            .await?
    } else {
        Default::default()
    };
    let origin = if fork.pontia_created {
        "pontia"
    } else {
        "discovered"
    };
    let session = match events
        .native_sessions()
        .resolve_subscription_session(
            "opencode",
            native,
            NativeSessionIdentity {
                launch_cwd: cwd.into(),
                client_session_file: None,
            },
            NativeSubscription {
                metadata: json!({"opencode_origin":origin}),
                binding_metadata: json!({"server_instance":instance}),
                runtime_environment: json!(runtime_environment),
                launch_mode: LaunchMode::Foreground,
                ..Default::default()
            },
            None,
        )
        .await
    {
        Ok(session) => session,
        Err(Error::NotFound(_) | Error::StateConflict(_) | Error::Unavailable(_)) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    events
        .store()
        .metadata()
        .patch_keys(
            &session,
            &[
                ("opencode_origin", json!(origin)),
                ("opencode_server_instance", json!(instance)),
            ],
        )
        .await?;
    events
        .report_client_fact(
            &session,
            None,
            EventType::SessionReady,
            json!({
                "client_session_key":native,
                "launch_cwd":cwd,
                "binding_metadata":{"server_instance":instance},
            }),
        )
        .await?;
    if let Some(title) = info["title"].as_str() {
        events
            .report_client_fact(
                &session,
                None,
                EventType::SessionTitleUpdated,
                json!({"title":title}),
            )
            .await?;
    }
    if let (Some(provider), Some(model)) = (
        info["model"]["providerID"].as_str(),
        info["model"]["id"].as_str(),
    ) {
        events
            .report_client_fact(
                &session,
                None,
                EventType::SessionModelUpdated,
                json!({"model":format!("{provider}/{model}")}),
            )
            .await?;
        events
            .report_client_fact(
                &session,
                None,
                EventType::SessionReasoningEffortUpdated,
                json!({"reasoning_effort":info["model"].get("variant").cloned().unwrap_or(Value::Null)}),
            )
            .await?;
    }
    finalize_fork(events, client, &session, native, fork).await?;
    events.store().session_mcp_servers(&session).await;
    Ok(Some(session))
}

async fn finalize_fork(
    events: &EventIngestService,
    client: &api::Client,
    child: &str,
    child_native: &str,
    fork: ForkAdoption<'_>,
) -> Result<()> {
    events
        .native_sessions()
        .record_fork(
            child,
            fork.parent_session,
            fork.turn_id,
            fork.boundary,
            json!({"opencode_parent":fork.parent_native}),
        )
        .await?;
    if fork.pontia_created {
        events
            .store()
            .metadata()
            .update_key(child, "opencode_origin", |_| Ok(json!("pontia")))
            .await?;
        crate::session::replay_environment(&events.store(), child, child_native, client, false)
            .await?;
    }
    Ok(())
}

pub(crate) async fn resume_terminal_session(
    events: &EventIngestService,
    session: &str,
    native: &str,
    cwd: &str,
    instance: &str,
) -> Result<()> {
    let Some(view) = events.store().queries().get_session(session).await? else {
        return Ok(());
    };
    if !matches!(view.state.as_str(), "exited" | "error") {
        return Ok(());
    }
    if events.store().queries().session_mode(session).await? == pontia_core::SessionMode::Bot {
        crate::session::restore_bot_config(&events.store(), view.workspace.as_deref(), Some(cwd))?;
    } else {
        events.store().require_active_workspace(cwd).await?;
    }
    events.store().session_mcp_servers(session).await;
    events
        .ingest_pontia_event(PontiaEvent::new(
            session,
            None,
            PontiaEventSource::RuntimeManager,
            "opencode",
            PontiaEventType::SessionResuming,
            json!({}),
        ))
        .await?;
    events
        .report_client_fact(
            session,
            None,
            EventType::SessionReady,
            json!({
                "client_session_key":native,
                "launch_cwd":cwd,
                "binding_metadata":{"server_instance":instance},
            }),
        )
        .await
}
