use crate::quota::{query_account, snapshot, transient};
use pontia_agent_control::client_contract::quota::*;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::process::Command;

const METHOD: &str = "_kiro/account/getUsage";

pub(crate) async fn query(command: Command, timeout: Duration) -> QuotaFetchOutcome {
    query_account(
        command,
        timeout,
        "kiro",
        METHOD,
        "Kiro usage timed out",
        unsupported,
        usage,
    )
    .await
}

pub(crate) fn unsupported(error: &agent_client_protocol::Error) -> bool {
    let details = error
        .data
        .as_ref()
        .and_then(|data| data["details"].as_str())
        .unwrap_or_default();
    [error.message.as_ref(), details].iter().any(|text| {
        let text = text.to_ascii_lowercase();
        ["unsupported method", "unknown method", "method not found"]
            .iter()
            .any(|s| text.contains(s))
    }) || details.contains(&format!(
        "Ext method \"{METHOD}\" has no persistence classification"
    ))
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
        return transient("Kiro");
    }
    let Ok(data) = Usage::deserialize(&value["data"]) else {
        return transient("Kiro");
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
            return transient("Kiro");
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
        return transient("Kiro");
    }
    snapshot(
        "kiro",
        ClientQuotaState::Available,
        data.plan_name,
        vec![],
        balances,
    )
}

#[cfg(test)]
mod tests;
