use std::{collections::BTreeMap, time::Duration};

use pontia_agent_control::client_contract::quota::*;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::auth::{account_request, read_connection};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RateLimits {
    rate_limits: Bucket,
    rate_limits_by_limit_id: Option<BTreeMap<String, Bucket>>,
    ordinary_usage_allowed: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    limit_id: Option<String>,
    limit_name: Option<String>,
    plan_type: Option<String>,
    primary: Option<Window>,
    secondary: Option<Window>,
    credits: Option<Credits>,
    individual_limit: Option<SpendLimit>,
    rate_limit_reached_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    used_percent: i32,
    window_duration_mins: Option<u64>,
    resets_at: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credits {
    has_credits: bool,
    unlimited: bool,
    balance: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpendLimit {
    remaining_percent: i32,
    resets_at: i64,
}

fn reset_at(seconds: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp(seconds)
        .ok()
        .and_then(quota_reset_at)
}

impl Bucket {
    fn append(self, id: &str, snapshot: &mut ClientQuotaSnapshot) {
        for (slot, window) in [("primary", self.primary), ("secondary", self.secondary)] {
            let Some(window) = window else { continue };
            let used = f64::from(window.used_percent.clamp(0, 100));
            let severity = match window.used_percent {
                _ if self.rate_limit_reached_type.is_some() => QuotaSeverity::Exhausted,
                100.. => QuotaSeverity::Exhausted,
                90.. => QuotaSeverity::Critical,
                75.. => QuotaSeverity::Warning,
                _ => QuotaSeverity::Normal,
            };
            let label = match window.window_duration_mins {
                Some(300) => "5-hour limit".into(),
                Some(10080) => "Weekly limit".into(),
                Some(minutes) => format!("{minutes}-minute limit"),
                None => format!("{slot} limit"),
            };
            snapshot.windows.push(QuotaWindow {
                id: format!("{id}:{slot}"),
                label,
                group: self.limit_name.clone(),
                scope: None,
                window_seconds: window.window_duration_mins.and_then(|m| m.checked_mul(60)),
                remaining_percent: Some(100.0 - used),
                used_percent: Some(used),
                resets_at: window.resets_at.and_then(reset_at),
                severity,
                is_primary: slot == "primary",
            });
        }
        if let Some(credits) = self.credits
            && (credits.has_credits || credits.unlimited)
        {
            snapshot.balances.push(QuotaBalance {
                id: format!("{id}:credits"),
                label: "Credits".into(),
                kind: QuotaBalanceKind::Prepaid,
                unit: BalanceUnit::Credits,
                currency: None,
                remaining: credits
                    .balance
                    .and_then(|b| b.parse::<f64>().ok())
                    .filter(|b| b.is_finite()),
                used: None,
                limit: None,
                remaining_percent: None,
                unlimited: credits.unlimited,
                enabled: true,
                resets_at: None,
            });
        }
        if let Some(limit) = self.individual_limit {
            snapshot.balances.push(QuotaBalance {
                id: format!("{id}:individual"),
                label: "Individual spending limit".into(),
                kind: QuotaBalanceKind::OverageCap,
                unit: BalanceUnit::Currency,
                currency: None,
                remaining: None,
                used: None,
                limit: None,
                remaining_percent: Some(f64::from(limit.remaining_percent.clamp(0, 100))),
                unlimited: false,
                enabled: true,
                resets_at: reset_at(limit.resets_at),
            });
        }
    }
}

pub(crate) struct CodexQuota;

const FETCH_TIMEOUT: Duration = Duration::from_secs(8);

impl ClientQuota for CodexQuota {
    fn supports_quota(&self, key: &str) -> bool {
        key == "default"
    }

    fn fetch<'a>(
        &'a self,
        key: &'a str,
        context: &'a QuotaContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientOperation<'a, QuotaFetchOutcome> {
        Box::pin(async move { Ok(fetch(key, context).await) })
    }
}

pub(crate) async fn fetch(key: &str, context: &QuotaContext<'_>) -> QuotaFetchOutcome {
    match tokio::time::timeout(FETCH_TIMEOUT, query(key, context)).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(detail)) => QuotaFetchOutcome::TransientError {
            detail: detail.into(),
        },
        Err(_) => QuotaFetchOutcome::Timeout {
            detail: "Codex quota query timed out".into(),
        },
    }
}

async fn query(key: &str, context: &QuotaContext<'_>) -> Result<QuotaFetchOutcome, &'static str> {
    let connection = read_connection(context)
        .await
        .map_err(|_| "Codex app-server unavailable")?;
    let Ok(response) = account_request(&connection).await else {
        return Ok(QuotaFetchOutcome::Timeout {
            detail: "Codex account query timed out".into(),
        });
    };
    let response = response.map_err(|_| "Codex account query failed")?;
    let state = match response.get("account") {
        Some(Value::Null) if response["requiresOpenaiAuth"] == false => {
            ClientQuotaState::NotApplicable
        }
        Some(Value::Null) => ClientQuotaState::Unauthenticated,
        Some(account) => match account["type"].as_str() {
            Some("chatgpt") => ClientQuotaState::Available,
            Some(_) => ClientQuotaState::NotApplicable,
            None => return Err("Invalid Codex account response"),
        },
        None => return Err("Invalid Codex account response"),
    };
    let now = pontia_core::time::utc_now()
        .format(&Rfc3339)
        .map_err(|_| "Invalid query timestamp")?;
    let mut snapshot = ClientQuotaSnapshot {
        client_type: "codex".into(),
        client_key: key.into(),
        state,
        error_code: state.error_code(),
        plan: None,
        usage_allowed: None,
        windows: Vec::new(),
        balances: Vec::new(),
        source: Some(QuotaSource::ActivePoll),
        fetched_at: None,
        checked_at: now,
        stale: false,
        next_refresh_at: None,
        detail: None,
    };
    if state == ClientQuotaState::Available {
        let result = connection
            .call(
                "account/rateLimits/read",
                json!({"excludeResetCreditDetails": true}),
            )
            .await
            .map_err(|_| "Codex rate limits query failed")?;
        let limits: RateLimits =
            serde_json::from_value(result).map_err(|_| "Invalid Codex rate limits response")?;
        snapshot.fetched_at = Some(
            pontia_core::time::utc_now()
                .format(&Rfc3339)
                .map_err(|_| "Invalid query timestamp")?,
        );
        snapshot.usage_allowed = limits.ordinary_usage_allowed;
        snapshot.plan = Some(QuotaPlanInfo {
            plan: limits
                .rate_limits
                .plan_type
                .clone()
                .or_else(|| response["account"]["planType"].as_str().map(str::to_owned)),
            account_label: response["account"]["email"].as_str().map(str::to_owned),
        });
        if let Some(buckets) = limits.rate_limits_by_limit_id.filter(|b| !b.is_empty()) {
            for (id, bucket) in buckets {
                bucket.append(&id, &mut snapshot);
            }
        } else {
            let id = limits
                .rate_limits
                .limit_id
                .clone()
                .unwrap_or_else(|| "codex".into());
            limits.rate_limits.append(&id, &mut snapshot);
        }
    }
    Ok(QuotaFetchOutcome::Resolved(Box::new(snapshot)))
}
