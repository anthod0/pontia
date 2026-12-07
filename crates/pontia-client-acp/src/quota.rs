use agent_client_protocol::{
    Agent, Client, ErrorCode, UntypedMessage,
    schema::ProtocolVersion,
    v1::{ConnectionTo, schema::InitializeRequest},
};
use pontia_agent_control::client_contract::{ClientOperation, quota::*};
use serde_json::{Value, json};
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use tokio::process::Command;

mod grok;

const FETCH_TIMEOUT: Duration = Duration::from_secs(8);

impl ClientQuota for crate::adapter::AcpAdapter {
    fn supports_quota(&self, key: &str) -> bool {
        matches!(key, "antigravity" | "kiro" | "grok") && self.config.agents.get(key).is_some()
    }

    fn cache_policy(&self, _: &str) -> QuotaCachePolicy {
        QuotaCachePolicy {
            fetch_timeout: FETCH_TIMEOUT,
            ..Default::default()
        }
    }

    fn fetch<'a>(
        &'a self,
        key: &'a str,
        ctx: &'a QuotaContext<'_>,
    ) -> ClientOperation<'a, QuotaFetchOutcome> {
        Box::pin(async move {
            Ok(match key {
                "antigravity" | "kiro" | "grok" => {
                    let agent = self.config.definition(key)?;
                    let launch = &agent.launch;
                    let Ok(Some(program)) = ctx.executable_with_path(
                        &launch.command,
                        launch.env.get("PATH").map(String::as_str),
                    ) else {
                        return Ok(QuotaFetchOutcome::TransientError {
                            detail: format!("{} executable not found", agent.name),
                        });
                    };
                    let mut command = tokio::process::Command::new(program);
                    command.env_clear().envs(ctx.vars).envs(&launch.env);
                    if key == "antigravity" {
                        crate::antigravity::quota::query(command, FETCH_TIMEOUT).await
                    } else {
                        command.args(&launch.args);
                        if key == "grok" {
                            grok::query(command, FETCH_TIMEOUT).await
                        } else {
                            crate::kiro::quota::query(command, FETCH_TIMEOUT).await
                        }
                    }
                }
                _ => QuotaFetchOutcome::unsupported(crate::SPEC.client_type, key),
            })
        })
    }
}

pub(crate) async fn query_account(
    command: Command,
    timeout: Duration,
    key: &'static str,
    method: &'static str,
    timeout_message: &'static str,
    parse: fn(Value) -> QuotaFetchOutcome,
) -> QuotaFetchOutcome {
    let result =
        crate::stdio::run_command(command, timeout, timeout_message, |streams| async move {
            Client
                .v1()
                .connect_with(streams, async |connection: ConnectionTo<Agent>| {
                    let init = connection
                        .send_request(InitializeRequest::new(ProtocolVersion::V1))
                        .block_task()
                        .await?;
                    if init.protocol_version != ProtocolVersion::V1 {
                        return Ok(Ok(QuotaFetchOutcome::unsupported("acp", key)));
                    }
                    let request = UntypedMessage::new(method, json!({}))?;
                    let outcome = match connection.send_request(request).block_task().await {
                        Ok(value) => parse(value),
                        Err(error)
                            if error.code == ErrorCode::METHOD_NOT_FOUND
                                || (key == "kiro" && crate::kiro::quota::unsupported(&error)) =>
                        {
                            QuotaFetchOutcome::unsupported("acp", key)
                        }
                        Err(error) if error.code == ErrorCode::AUTH_REQUIRED => {
                            snapshot(key, ClientQuotaState::Unauthenticated, None, vec![], vec![])
                        }
                        Err(_) => transient(key),
                    };
                    Ok(Ok(outcome))
                })
                .await
        })
        .await;
    match result {
        Ok(outcome) => outcome,
        Err(pontia_core::Error::Unavailable(detail)) => {
            QuotaFetchOutcome::TransientError { detail }
        }
        Err(_) => transient(key),
    }
}

pub(crate) fn transient(key: &str) -> QuotaFetchOutcome {
    QuotaFetchOutcome::TransientError {
        detail: format!("Could not read {key} quota"),
    }
}

pub(crate) fn snapshot(
    key: &str,
    state: ClientQuotaState,
    plan: Option<String>,
    windows: Vec<QuotaWindow>,
    balances: Vec<QuotaBalance>,
) -> QuotaFetchOutcome {
    let checked_at = pontia_core::time::utc_now()
        .format(&Rfc3339)
        .expect("UTC timestamp");
    QuotaFetchOutcome::Resolved(Box::new(ClientQuotaSnapshot {
        client_type: "acp".into(),
        client_key: key.into(),
        state,
        plan: plan.map(|plan| QuotaPlanInfo {
            plan: Some(plan),
            account_label: None,
        }),
        usage_allowed: None,
        windows,
        balances,
        source: Some(QuotaSource::ActivePoll),
        fetched_at: (state == ClientQuotaState::Available).then(|| checked_at.clone()),
        checked_at,
        stale: false,
        next_refresh_at: None,
        detail: None,
    }))
}
