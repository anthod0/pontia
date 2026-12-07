use std::time::Duration;

use agent_client_protocol::{
    Agent, Client, ErrorCode, UntypedMessage,
    schema::ProtocolVersion,
    v1::{ConnectionTo, schema::InitializeRequest},
};
use pontia_agent_control::client_contract::quota::*;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::process::Command;

const METHOD: &str = "_kiro/account/getUsage";

pub(crate) async fn query(command: Command, timeout: Duration) -> QuotaFetchOutcome {
    let result = crate::stdio::run_command(
        command,
        timeout,
        "Kiro usage timed out",
        |streams| async move {
            Client
                .v1()
                .connect_with(streams, async |connection: ConnectionTo<Agent>| {
                    let init = connection
                        .send_request(InitializeRequest::new(ProtocolVersion::V1))
                        .block_task()
                        .await?;
                    if init.protocol_version != ProtocolVersion::V1 {
                        return Ok(Ok(QuotaFetchOutcome::unsupported("acp", "kiro")));
                    }
                    // Kiro 3.8.2 implements getUsage without advertising it at initialize.
                    let request = UntypedMessage::new(METHOD, json!({}))?;
                    let outcome = match connection.send_request(request).block_task().await {
                        Ok(value) => usage(value),
                        Err(error) if unsupported(&error) => {
                            QuotaFetchOutcome::unsupported("acp", "kiro")
                        }
                        Err(error) if error.code == ErrorCode::AUTH_REQUIRED => {
                            snapshot(ClientQuotaState::Unauthenticated, None, vec![])
                        }
                        Err(_) => transient(),
                    };
                    Ok(Ok(outcome))
                })
                .await
        },
    )
    .await;
    match result {
        Ok(outcome) => outcome,
        Err(pontia_core::Error::Unavailable(detail)) => {
            QuotaFetchOutcome::TransientError { detail }
        }
        Err(_) => transient(),
    }
}

fn unsupported(error: &agent_client_protocol::Error) -> bool {
    let details = error
        .data
        .as_ref()
        .and_then(|data| data["details"].as_str())
        .unwrap_or_default();
    error.code == ErrorCode::METHOD_NOT_FOUND
        || [error.message.as_ref(), details].iter().any(|text| {
            let text = text.to_ascii_lowercase();
            ["unsupported method", "unknown method", "method not found"]
                .iter()
                .any(|s| text.contains(s))
        })
        || details.contains(&format!(
            "Ext method \"{METHOD}\" has no persistence classification"
        ))
}

fn transient() -> QuotaFetchOutcome {
    QuotaFetchOutcome::TransientError {
        detail: "Could not read Kiro quota".into(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    plan_name: Option<String>,
    billing_cycle_reset: Option<String>,
    usage_breakdowns: Vec<Breakdown>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Breakdown {
    resource_type: String,
    display_name: String,
    used: f64,
    limit: Option<f64>,
    has_limit: bool,
}

fn usage(value: Value) -> QuotaFetchOutcome {
    if value["success"] != true {
        return transient();
    }
    let Ok(data) = Usage::deserialize(&value["data"]) else {
        return transient();
    };
    let reset = data.billing_cycle_reset.and_then(|date| {
        OffsetDateTime::parse(&format!("{date}T00:00:00Z"), &Rfc3339)
            .ok()
            .and_then(quota_reset_at)
    });
    let mut balances = vec![];
    for item in data
        .usage_breakdowns
        .into_iter()
        .filter(|item| item.resource_type == "CREDIT")
    {
        let limit = item.limit.filter(|v| *v >= 0.0 && item.has_limit);
        if item.used < 0.0 || (item.has_limit && limit.is_none()) {
            return transient();
        }
        let remaining = limit.map(|total| (total - item.used).max(0.0));
        balances.push(QuotaBalance {
            id: item.resource_type,
            label: item.display_name,
            kind: QuotaBalanceKind::Allowance,
            unit: BalanceUnit::Credits,
            currency: None,
            used: Some(item.used),
            remaining,
            limit,
            remaining_percent: remaining
                .zip(limit)
                .and_then(|(left, total)| (total > 0.0).then(|| left / total * 100.0)),
            unlimited: !item.has_limit,
            enabled: true,
            resets_at: reset.clone(),
        });
    }
    if balances.is_empty() {
        return transient();
    }
    snapshot(ClientQuotaState::Available, data.plan_name, balances)
}

fn snapshot(
    state: ClientQuotaState,
    plan: Option<String>,
    balances: Vec<QuotaBalance>,
) -> QuotaFetchOutcome {
    let checked_at = pontia_core::time::utc_now()
        .format(&Rfc3339)
        .expect("UTC timestamp");
    QuotaFetchOutcome::Resolved(Box::new(ClientQuotaSnapshot {
        client_type: "acp".into(),
        client_key: "kiro".into(),
        state,
        plan: plan.map(|plan| QuotaPlanInfo {
            plan: Some(plan),
            account_label: None,
        }),
        usage_allowed: None,
        windows: vec![],
        balances,
        source: Some(QuotaSource::ActivePoll),
        fetched_at: (state == ClientQuotaState::Available).then(|| checked_at.clone()),
        checked_at,
        stale: false,
        next_refresh_at: None,
        detail: None,
    }))
}

#[cfg(test)]
mod tests;
