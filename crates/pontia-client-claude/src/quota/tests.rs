use super::*;
use serde_json::{Value, json};

fn read(value: Value) -> ClientQuotaSnapshot {
    let QuotaFetchOutcome::Resolved(snapshot) =
        parse("default", &serde_json::to_vec(&value).unwrap())
    else {
        panic!("expected a resolved snapshot");
    };
    *snapshot
}

#[test]
fn normalizes_account_and_model_windows() {
    let result = read(json!({
        "subscription_type": "max", "rate_limits_available": true,
        "rate_limits": {
            "five_hour": {"utilization": 12.5, "resets_at": "2026-12-05T12:00:00+08:00"},
            "seven_day": {"utilization": 75},
            "seven_day_sonnet": {"utilization": 90},
            "seven_day_opus": {"utilization": 108},
            "seven_day_oauth_apps": {"utilization": null, "resets_at": "1970-01-01T00:00:00Z"},
            "model_scoped": [{"display_name": "Fable", "utilization": -2}]
        }
    }));
    assert_eq!(result.plan.unwrap().plan.as_deref(), Some("max"));
    assert_eq!(result.state, ClientQuotaState::Available);
    assert_eq!(result.fetched_at.as_ref(), Some(&result.checked_at));
    assert_eq!(result.source, Some(QuotaSource::ActivePoll));
    assert_eq!(result.windows.len(), 6);
    let windows = &result.windows;
    assert!(windows[0].is_primary);
    assert_eq!(windows[0].remaining_percent, Some(87.5));
    assert_eq!(windows[0].window_seconds, Some(18000));
    assert_eq!(
        windows[0].resets_at.as_deref(),
        Some("2026-12-05T04:00:00.000Z")
    );
    assert_eq!(windows[1].severity, QuotaSeverity::Warning);
    assert_eq!(windows[2].scope.as_deref(), Some("Sonnet"));
    assert_eq!(windows[2].severity, QuotaSeverity::Critical);
    assert_eq!(windows[3].scope.as_deref(), Some("Opus"));
    assert_eq!(windows[3].used_percent, Some(100.0));
    assert_eq!(windows[3].severity, QuotaSeverity::Exhausted);
    assert_eq!(windows[4].remaining_percent, None);
    assert_eq!(windows[4].resets_at, None);
    assert_eq!(windows[5].scope.as_deref(), Some("Fable"));
    assert_eq!(windows[5].remaining_percent, Some(100.0));
    assert!(
        windows[1..]
            .iter()
            .all(|w| w.window_seconds == Some(604800) && !w.is_primary)
    );
}

#[test]
fn converts_extra_usage_cents_and_preserves_missing_amounts() {
    for (limit, used, enabled) in [(Some(1250), Some(375), true), (None, None, false)] {
        let result = read(json!({"rate_limits_available": true, "rate_limits": {
            "five_hour": null, "extra_usage": {"monthly_limit": limit, "used_credits": used,
            "currency":"eur", "is_enabled":enabled}
        }}));
        assert!(result.windows.is_empty());
        let balance = &result.balances[0];
        assert_eq!(balance.currency.as_deref(), Some("EUR"));
        assert_eq!(balance.kind, QuotaBalanceKind::OverageCap);
        assert_eq!(balance.unit, BalanceUnit::Currency);
        assert_eq!(balance.enabled, enabled);
        assert_eq!(balance.limit, enabled.then_some(12.5));
        assert_eq!(balance.used, enabled.then_some(3.75));
        assert_eq!(balance.remaining, enabled.then_some(8.75));
        assert_eq!(balance.remaining_percent, None);
    }
}

#[test]
fn distinguishes_inapplicable_unsupported_and_signed_out() {
    for (reply, state) in [
        (
            json!({"rate_limits_available":false, "rate_limits":null}),
            ClientQuotaState::NotApplicable,
        ),
        (
            json!({"error":"unsupported"}),
            ClientQuotaState::Unsupported,
        ),
        (
            json!({"error":"unauthenticated"}),
            ClientQuotaState::Unauthenticated,
        ),
    ] {
        let result = read(reply);
        assert_eq!(result.state, state);
        assert!(result.fetched_at.is_none());
    }
}

#[test]
fn maps_throttling_and_discards_untrusted_diagnostics() {
    assert!(matches!(
        parse("default", br#"{"error":"rate_limited"}"#),
        QuotaFetchOutcome::RateLimited { .. }
    ));
    for input in [
        b"secret".as_slice(),
        br#"{"error":"secret"}"#,
        br#"{"rate_limits_available":true,"rate_limits":null}"#,
    ] {
        let QuotaFetchOutcome::TransientError { detail } = parse("default", input) else {
            panic!("expected transient failure")
        };
        assert!(!detail.contains("secret"));
    }
}
