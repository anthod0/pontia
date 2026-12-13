use crate::quota::{query_account, snapshot, transient};
use pontia_agent_control::client_contract::quota::*;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::process::Command;

pub(super) async fn query(command: Command, timeout: Duration) -> QuotaFetchOutcome {
    query_account(
        command,
        timeout,
        "grok",
        "_x.ai/billing",
        "Grok billing timed out",
        |_| false,
        billing,
    )
    .await
}

#[derive(Deserialize)]
struct Billing {
    config: Option<Config>,
    subscription_tier: Option<String>,
    on_demand_enabled: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    credit_usage_percent: Option<f64>,
    current_period: Option<Period>,
    prepaid_balance: Option<Cents>,
    on_demand_cap: Option<Cents>,
    on_demand_used: Option<Cents>,
}

#[derive(Default, Deserialize)]
struct Period {
    #[serde(rename = "type")]
    kind: Option<String>,
    end: Option<String>,
}

#[derive(Deserialize)]
struct Cents {
    #[serde(default)]
    val: i64,
}

impl Cents {
    fn dollars(self) -> f64 {
        self.val as f64 / 100.0
    }
}

fn billing(value: Value) -> QuotaFetchOutcome {
    let Ok(data) = Billing::deserialize(value) else {
        return transient("Grok");
    };
    let config = data.config.unwrap_or_default();
    let mut windows = vec![];
    if let Some(used) = config.credit_usage_percent {
        if !(0.0..=100.0).contains(&used) {
            return transient("Grok");
        }
        let period = config.current_period.unwrap_or_default();
        let (label, seconds) = match period.kind.as_deref() {
            Some("USAGE_PERIOD_TYPE_WEEKLY") => ("Weekly", Some(604_800)),
            Some("USAGE_PERIOD_TYPE_MONTHLY") => ("Monthly", None),
            _ => ("Credits", None),
        };
        let remaining = 100.0 - used;
        windows.push(QuotaWindow {
            id: "credits".into(),
            label: label.into(),
            window_seconds: seconds,
            used_percent: Some(used),
            remaining_percent: Some(remaining),
            resets_at: period
                .end
                .and_then(|end| OffsetDateTime::parse(&end, &Rfc3339).ok())
                .and_then(quota_reset_at),
            severity: if remaining == 0.0 {
                QuotaSeverity::Exhausted
            } else if remaining <= 10.0 {
                QuotaSeverity::Critical
            } else if remaining <= 25.0 {
                QuotaSeverity::Warning
            } else {
                QuotaSeverity::Normal
            },
            group: None,
            scope: None,
            is_primary: true,
        });
    }
    let mut balances = vec![];
    if let Some(balance) = config.prepaid_balance {
        balances.push(QuotaBalance {
            id: "prepaid".into(),
            label: "Prepaid balance".into(),
            kind: QuotaBalanceKind::Prepaid,
            remaining: Some(balance.dollars()),
            used: None,
            limit: None,
            enabled: true,
            currency: Some("USD".into()),
            unit: BalanceUnit::Currency,
            unlimited: false,
            resets_at: None,
            remaining_percent: None,
        });
    }
    if config.on_demand_cap.is_some() || config.on_demand_used.is_some() {
        let limit = config.on_demand_cap.map(Cents::dollars);
        let used = config.on_demand_used.map(Cents::dollars);
        balances.push(QuotaBalance {
            id: "extra_usage".into(),
            label: "On-demand usage".into(),
            kind: QuotaBalanceKind::OverageCap,
            remaining: limit.zip(used).map(|(cap, used)| (cap - used).max(0.0)),
            used,
            limit,
            enabled: data
                .on_demand_enabled
                .unwrap_or_else(|| limit.is_some_and(|cap| cap > 0.0)),
            currency: Some("USD".into()),
            unit: BalanceUnit::Currency,
            unlimited: false,
            resets_at: None,
            remaining_percent: None,
        });
    }
    if data.subscription_tier.is_none() && balances.is_empty() && windows.is_empty() {
        return transient("Grok");
    }
    snapshot(
        "grok",
        ClientQuotaState::Available,
        data.subscription_tier,
        windows,
        balances,
    )
}

#[cfg(test)]
mod tests;
