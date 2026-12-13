use super::*;
use crate::quota::FETCH_TIMEOUT;
use serde_json::json;

async fn fetch(response: Value) -> QuotaFetchOutcome {
    let mut command = Command::new("python3");
    command.args(["-c", r#"
import json, sys
init = json.loads(input())
assert init['method'] == 'initialize'
print(json.dumps(dict(jsonrpc='2.0', id=init['id'], result={'protocolVersion': 1, 'agentCapabilities': {}})), flush=True)
billing = json.loads(input())
assert billing['method'] == '_x.ai/billing' and billing['params'] == {}
print(json.dumps(dict(jsonrpc='2.0', id=billing['id'], **json.loads(sys.argv[1]))), flush=True)
sys.stdin.read()
"#]).arg(response.to_string());
    query(command, FETCH_TIMEOUT).await
}

fn resolved(outcome: QuotaFetchOutcome) -> Box<ClientQuotaSnapshot> {
    match outcome {
        QuotaFetchOutcome::Resolved(snapshot) => snapshot,
        other => panic!("Expected resolved quota, got {other:?}"),
    }
}

#[tokio::test]
async fn maps_weekly_billing_and_usd_balances() {
    let snapshot = resolved(
        fetch(json!({"result":{
            "subscription_tier":"SuperGrok Heavy", "on_demand_enabled":false,
            "config":{
                "creditUsagePercent":42.5,
                "currentPeriod":{"type":"USAGE_PERIOD_TYPE_WEEKLY","end":"2026-06-08T00:00:00Z"},
                "prepaidBalance":{"val":1250},"onDemandCap":{"val":5000},"onDemandUsed":{"val":355}
            }
        }}))
        .await,
    );
    assert_eq!(snapshot.client_key, "grok");
    assert_eq!(snapshot.state, ClientQuotaState::Available);
    assert_eq!(
        snapshot.plan.unwrap().plan.as_deref(),
        Some("SuperGrok Heavy")
    );
    let [window] = snapshot.windows.as_slice() else {
        panic!("Expected one billing window")
    };
    assert_eq!(window.used_percent, Some(42.5));
    assert_eq!(window.remaining_percent, Some(57.5));
    assert_eq!(window.window_seconds, Some(604_800));
    assert_eq!(
        window.resets_at.as_deref(),
        Some("2026-06-08T00:00:00.000Z")
    );
    let [prepaid, overage] = snapshot.balances.as_slice() else {
        panic!("Expected prepaid and on-demand balances")
    };
    for balance in [prepaid, overage] {
        assert_eq!(balance.unit, BalanceUnit::Currency);
        assert_eq!(balance.currency.as_deref(), Some("USD"));
    }
    assert_eq!(prepaid.kind, QuotaBalanceKind::Prepaid);
    assert_eq!(prepaid.remaining, Some(12.5));
    assert_eq!(overage.kind, QuotaBalanceKind::OverageCap);
    assert_eq!(overage.limit, Some(50.0));
    assert_eq!(overage.used, Some(3.55));
    assert_eq!(overage.remaining, Some(46.45));
    assert!(!overage.enabled);
}

#[tokio::test]
async fn preserves_partial_billing_without_inventing_usage() {
    let result = resolved(fetch(json!({"result":{"config":{"prepaidBalance":{}}}})).await);
    assert!(result.plan.is_none());
    assert!(result.windows.is_empty());
    assert_eq!(result.balances.len(), 1);
    assert_eq!(result.balances[0].remaining, Some(0.0));

    let result = resolved(
        fetch(json!({"result":{"config":{
            "currentPeriod":{"type":"USAGE_PERIOD_TYPE_MONTHLY"},
            "creditUsagePercent":0,
            "onDemandCap":{"val":500}
        }}}))
        .await,
    );
    assert_eq!(result.windows[0].label, "Monthly");
    assert_eq!(result.windows[0].remaining_percent, Some(100.0));
    assert!(result.windows[0].resets_at.is_none());
    let overage = &result.balances[0];
    assert!(overage.enabled);
    assert_eq!(overage.limit, Some(5.0));
    assert!(overage.used.is_none());
    assert!(overage.remaining.is_none());
}

#[tokio::test]
async fn distinguishes_authentication_missing_method_and_service_failure() {
    for (code, message, state) in [
        (
            -32000,
            "Authentication required",
            ClientQuotaState::Unauthenticated,
        ),
        (-32601, "Method not found", ClientQuotaState::Unsupported),
    ] {
        let result = resolved(fetch(json!({"error":{"code":code,"message":message}})).await);
        assert_eq!(result.state, state);
        assert!(result.fetched_at.is_none());
    }
    for response in [
        json!({"error":{"code":-32603,"message":"Internal error"}}),
        json!({"result":{"config":null}}),
    ] {
        assert!(matches!(
            fetch(response).await,
            QuotaFetchOutcome::TransientError { .. }
        ));
    }
}

#[tokio::test]
async fn stalled_agent_reports_timeout() {
    let mut command = Command::new("sleep");
    command.arg("5");
    assert!(matches!(query(command, Duration::from_millis(100)).await,
        QuotaFetchOutcome::TransientError { detail } if detail.contains("timed out")));
}
