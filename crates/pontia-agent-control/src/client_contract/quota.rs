//! Client-neutral subscription quota reported by a client integration.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{ClientOperation, auth::rfc3339};

/// The device environment used to locate the client and query quota.
pub type QuotaContext<'a> = super::DetectionContext<'a>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientQuotaState {
    Available,
    Unauthenticated,
    NotApplicable,
    RateLimited,
    Unavailable,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaErrorCode {
    Timeout,
    Unauthenticated,
    RateLimited,
    Unavailable,
}

impl ClientQuotaState {
    pub fn error_code(self) -> Option<QuotaErrorCode> {
        match self {
            Self::Unauthenticated => Some(QuotaErrorCode::Unauthenticated),
            Self::RateLimited => Some(QuotaErrorCode::RateLimited),
            Self::Unavailable => Some(QuotaErrorCode::Unavailable),
            Self::Available | Self::NotApplicable | Self::Unsupported => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaSource {
    ActivePoll,
    PassiveEvent,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaSeverity {
    Normal,
    Warning,
    Critical,
    Exhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaBalanceKind {
    Prepaid,
    Allowance,
    OverageCap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceUnit {
    Credits,
    Currency,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<u64>,
    /// Percentage from 0 to 100 when reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    pub severity: QuotaSeverity,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaBalance {
    pub id: String,
    pub label: String,
    pub kind: QuotaBalanceKind,
    pub unit: BalanceUnit,
    /// ISO 4217 code for amounts expressed in major currency units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    pub unlimited: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaPlanInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientQuotaSnapshot {
    pub client_type: String,
    pub client_key: String,
    pub state: ClientQuotaState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<QuotaErrorCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<QuotaPlanInfo>,
    /// Explicit upstream decision, independent of the reported percentages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_allowed: Option<bool>,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub balances: Vec<QuotaBalance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<QuotaSource>,
    /// Time of the last successful fetch, retained for stale data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    pub checked_at: String,
    pub stale: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_refresh_at: Option<String>,
    /// Sanitized diagnostic suitable for display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug)]
pub enum QuotaFetchOutcome {
    Resolved(Box<ClientQuotaSnapshot>),
    RateLimited {
        retry_after: Option<Duration>,
        detail: Option<String>,
    },
    Timeout {
        detail: String,
    },
    TransientError {
        detail: String,
    },
}

impl QuotaFetchOutcome {
    pub fn unsupported(client_type: &str, client_key: &str) -> Self {
        Self::Resolved(Box::new(ClientQuotaSnapshot::empty(
            client_type,
            client_key,
            ClientQuotaState::Unsupported,
            pontia_core::time::utc_now(),
        )))
    }

    pub(crate) fn into_snapshot(self, client_type: &str, client_key: &str) -> ClientQuotaSnapshot {
        let timed_out = matches!(self, Self::Timeout { .. });
        let (state, detail, retry_after) = match self {
            Self::Resolved(snapshot) => return *snapshot,
            Self::RateLimited {
                retry_after,
                detail,
            } => (ClientQuotaState::RateLimited, detail, retry_after),
            Self::Timeout { detail } | Self::TransientError { detail } => {
                (ClientQuotaState::Unavailable, Some(detail), None)
            }
        };
        let now = pontia_core::time::utc_now();
        let mut snapshot = ClientQuotaSnapshot::empty(client_type, client_key, state, now);
        if timed_out {
            snapshot.error_code = Some(QuotaErrorCode::Timeout);
        }
        snapshot.detail = detail;
        snapshot.next_refresh_at = retry_after
            .and_then(|delay| now.checked_add(delay.try_into().ok()?))
            .map(rfc3339);
        snapshot
    }
}

impl ClientQuotaSnapshot {
    fn empty(
        client_type: &str,
        client_key: &str,
        state: ClientQuotaState,
        checked_at: OffsetDateTime,
    ) -> Self {
        Self {
            client_type: client_type.into(),
            client_key: client_key.into(),
            state,
            error_code: state.error_code(),
            plan: None,
            usage_allowed: None,
            windows: vec![],
            balances: vec![],
            source: None,
            fetched_at: None,
            checked_at: rfc3339(checked_at),
            stale: false,
            next_refresh_at: None,
            detail: None,
        }
    }
}

pub trait ClientQuota: Send + Sync {
    /// Checks client support without I/O.
    fn supports_quota(&self, key: &str) -> bool;

    fn fetch<'a>(
        &'a self,
        key: &'a str,
        ctx: &'a QuotaContext<'_>,
    ) -> ClientOperation<'a, QuotaFetchOutcome>;
}

/// Formats a quota window or balance reset time, omitting epoch sentinels.
pub fn quota_reset_at(time: OffsetDateTime) -> Option<String> {
    (time.unix_timestamp() > 0).then(|| rfc3339(time))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quota_failure_codes_are_independent_of_diagnostic_text() {
        for (outcome, code) in [
            (
                QuotaFetchOutcome::Timeout {
                    detail: "no reply".into(),
                },
                "timeout",
            ),
            (
                QuotaFetchOutcome::TransientError {
                    detail: "timeout".into(),
                },
                "unavailable",
            ),
        ] {
            let snapshot = outcome.into_snapshot("example", "default");
            assert_eq!(snapshot.state, ClientQuotaState::Unavailable);
            assert_eq!(json!(snapshot)["error_code"], code);
        }
    }

    #[test]
    fn rate_limit_preserves_the_retry_hint_without_fetched_data() {
        let snapshot = QuotaFetchOutcome::RateLimited {
            retry_after: Some(Duration::from_secs(30)),
            detail: Some("Wait before retrying".into()),
        }
        .into_snapshot("claude", "default");
        assert_eq!(snapshot.state, ClientQuotaState::RateLimited);
        assert_eq!(json!(snapshot)["error_code"], "rate_limited");
        assert_eq!(snapshot.detail.as_deref(), Some("Wait before retrying"));
        assert!(snapshot.fetched_at.is_none());
        let parse_time = |s: &str| {
            OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).unwrap()
        };
        assert_eq!(
            (parse_time(&snapshot.next_refresh_at.unwrap()) - parse_time(&snapshot.checked_at))
                .whole_seconds(),
            30
        );
    }

    #[test]
    fn sparse_snapshot_keeps_unknown_values_absent_and_defaults_collections() {
        let mut wire = json!({
            "client_type": "example", "client_key": "default", "state": "not_applicable",
            "checked_at": "2026-01-01T00:00:00.000Z", "stale": false
        });
        let snapshot: ClientQuotaSnapshot = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(snapshot.state, ClientQuotaState::NotApplicable);
        wire["windows"] = json!([]);
        wire["balances"] = json!([]);
        assert_eq!(serde_json::to_value(snapshot).unwrap(), wire);
    }

    #[test]
    fn stale_snapshot_round_trips_window_and_balance_independently() {
        let wire = json!({
            "client_type": "example", "client_key": "default", "state": "rate_limited",
            "checked_at": "2026-01-01T00:05:00.000Z", "stale": true,
            "fetched_at": "2026-01-01T00:00:00.000Z", "source": "active_poll",
            "usage_allowed": false, "plan": {"plan": "pro"},
            "windows": [{"id": "weekly", "label": "Weekly", "severity": "exhausted",
                         "remaining_percent": 0.0, "is_primary": true}],
            "balances": [{"id": "extra", "label": "Extra usage", "kind": "overage_cap",
                          "unit": "currency", "currency": "USD", "remaining": 2.75,
                          "unlimited": false, "enabled": true}]
        });
        let snapshot: ClientQuotaSnapshot = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(snapshot).unwrap(), wire);
    }

    #[test]
    fn reset_time_omits_sentinels_and_preserves_milliseconds_in_utc() {
        for seconds in [-1, 0] {
            assert_eq!(
                quota_reset_at(OffsetDateTime::from_unix_timestamp(seconds).unwrap()),
                None
            );
        }
        let time = OffsetDateTime::from_unix_timestamp_nanos(1_234_567_000)
            .unwrap()
            .to_offset(time::UtcOffset::from_hms(2, 0, 0).unwrap());
        assert_eq!(
            quota_reset_at(time).as_deref(),
            Some("1970-01-01T00:00:01.234Z")
        );
    }
}
