use std::{process::Stdio, time::Duration};

use pontia_agent_control::client_contract::quota::{
    ClientQuotaSnapshot, ClientQuotaState, QuotaFetchOutcome, QuotaSeverity, QuotaSource,
    QuotaWindow, quota_reset_at,
};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::process::Command;

#[derive(Deserialize)]
struct Usage {
    command: UsageCommand,
}

#[derive(Deserialize)]
struct UsageCommand {
    data: UsageData,
}

#[derive(Deserialize)]
struct UsageData {
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    buckets: Vec<Bucket>,
}

#[derive(Deserialize)]
struct Bucket {
    id: String,
    name: String,
    window: String,
    remaining_fraction: f64,
    #[serde(default, with = "time::serde::rfc3339::option")]
    reset_time: Option<OffsetDateTime>,
}

pub(crate) async fn query(mut agy: Command, timeout: Duration) -> QuotaFetchOutcome {
    let output = agy
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = match tokio::time::timeout(timeout, output).await {
        Ok(Ok(output)) => output,
        Ok(Err(_)) => return transient("Could not execute Antigravity usage"),
        Err(_) => {
            return QuotaFetchOutcome::Timeout {
                detail: "Antigravity usage timed out".into(),
            };
        }
    };
    let (state, windows) = match serde_json::from_slice::<Usage>(&output.stdout) {
        Ok(usage) if output.status.success() => {
            let windows: Vec<_> = usage
                .command
                .data
                .groups
                .into_iter()
                .flat_map(|group| {
                    group
                        .buckets
                        .into_iter()
                        .map(move |bucket| bucket.into_window(&group.name))
                })
                .collect();
            if windows.is_empty() {
                return transient("Antigravity reported no quota windows");
            }
            (ClientQuotaState::Available, windows)
        }
        _ if signed_out(&output.stdout) || signed_out(&output.stderr) => {
            (ClientQuotaState::Unauthenticated, vec![])
        }
        _ => return transient("Could not read Antigravity quota"),
    };
    let checked_at = pontia_core::time::utc_now()
        .format(&Rfc3339)
        .expect("UTC timestamp");
    QuotaFetchOutcome::Resolved(Box::new(ClientQuotaSnapshot {
        client_type: "acp".into(),
        client_key: "antigravity".into(),
        state,
        error_code: state.error_code(),
        plan: None,
        usage_allowed: None,
        windows,
        balances: vec![],
        source: Some(QuotaSource::ActivePoll),
        fetched_at: (state == ClientQuotaState::Available).then(|| checked_at.clone()),
        checked_at,
        stale: false,
        next_refresh_at: None,
        detail: None,
    }))
}

fn signed_out(bytes: &[u8]) -> bool {
    let message = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    [
        "not logged in",
        "not signed in",
        "unauthenticated",
        "authentication required",
    ]
    .iter()
    .any(|marker| message.contains(marker))
}

fn transient(detail: &str) -> QuotaFetchOutcome {
    QuotaFetchOutcome::TransientError {
        detail: detail.into(),
    }
}

impl Bucket {
    fn into_window(self, group: &str) -> QuotaWindow {
        let remaining = (self.remaining_fraction * 100.0).clamp(0.0, 100.0);
        QuotaWindow {
            id: self.id,
            label: self.name,
            group: Some(group.into()),
            scope: None,
            window_seconds: match self.window.as_str() {
                "5h" => Some(18_000),
                "weekly" => Some(604_800),
                _ => None,
            },
            remaining_percent: Some(remaining),
            used_percent: Some(100.0 - remaining),
            resets_at: self.reset_time.and_then(quota_reset_at),
            severity: if remaining == 0.0 {
                QuotaSeverity::Exhausted
            } else if remaining <= 10.0 {
                QuotaSeverity::Critical
            } else if remaining <= 25.0 {
                QuotaSeverity::Warning
            } else {
                QuotaSeverity::Normal
            },
            is_primary: group == "Gemini Models" && self.window == "5h",
        }
    }
}

#[cfg(test)]
mod tests;
