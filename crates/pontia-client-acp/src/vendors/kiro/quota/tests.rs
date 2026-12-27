use super::*;
use serde_json::json;

async fn query_fixture(reply: Value) -> QuotaFetchOutcome {
    let mut command = Command::new("python3");
    command.args(["-c", r#"
import json, sys
for method, response in [
    ('initialize', {'result': {'protocolVersion': 1, 'agentCapabilities': {'_meta': {'kiro': {'extensionMethods': []}}}}}),
    ('_kiro/account/getUsage', json.loads(sys.argv[1])),
]:
    request = json.loads(input())
    assert request['method'] == method
    print(json.dumps(dict(jsonrpc='2.0', id=request['id'], **response)), flush=True)
sys.stdin.read()
"#]).arg(reply.to_string());
    query(command, Duration::from_secs(5)).await
}

fn credits() -> Value {
    json!({"success":true,"message":"Plan: KIRO POWER | 1 usage breakdowns","data":{
        "planName":"KIRO POWER","billingCycleReset":"2027-01-01","overagesEnabled":false,
        "isEnterprise":true,"usageBreakdowns":[{"resourceType":"CREDIT","displayName":"Credits",
        "used":1641.81,"limit":10000,"percentage":16,"currentOverages":0,"overageRate":0.04,
        "overageCharges":0,"currency":"USD","hasLimit":true}],
        "bonusCredits":[],"addOnCredits":[],"overageCapable":true}})
}

fn resolved(outcome: QuotaFetchOutcome) -> Box<ClientQuotaSnapshot> {
    match outcome {
        QuotaFetchOutcome::Resolved(snapshot) => snapshot,
        other => panic!("Expected resolved quota, got {other:?}"),
    }
}

#[tokio::test]
async fn fetches_unadvertised_usage_and_maps_credit_allowance() {
    let result = resolved(query_fixture(json!({"result":credits()})).await);
    assert_eq!(result.state, ClientQuotaState::Available);
    assert_eq!(result.plan.unwrap().plan.as_deref(), Some("KIRO POWER"));
    assert_eq!(result.source, Some(QuotaSource::ActivePoll));
    assert_eq!(result.fetched_at.as_ref(), Some(&result.checked_at));
    assert_eq!(result.balances.len(), 1);
    let balance = &result.balances[0];
    assert_eq!(balance.kind, QuotaBalanceKind::Allowance);
    assert_eq!(balance.unit, BalanceUnit::Credits);
    assert_eq!(balance.currency, None);
    assert_eq!(balance.used, Some(1641.81));
    assert_eq!(balance.limit, Some(10000.0));
    assert_eq!(balance.remaining, Some(8358.19));
    assert!((balance.remaining_percent.unwrap() - 83.5819).abs() < 1e-8);
    assert_eq!(
        balance.resets_at.as_deref(),
        Some("2027-01-01T00:00:00.000Z")
    );
}

#[tokio::test]
async fn distinguishes_missing_method_auth_and_service_errors() {
    for error in [
        json!({"code":-32601,"message":"Method not found"}),
        json!({"code":-32603,"message":"Internal error","data":{"details":"Ext method \"_kiro/account/getUsage\" has no persistence classification."}}),
        json!({"code":-32603,"message":"Unsupported method"}),
    ] {
        assert_eq!(
            resolved(query_fixture(json!({"error":error})).await).state,
            ClientQuotaState::Unsupported
        );
    }
    let auth =
        resolved(query_fixture(json!({"error":{"code":-32000,"message":"Auth required"}})).await);
    assert_eq!(auth.state, ClientQuotaState::Unauthenticated);
    assert!(auth.fetched_at.is_none());
    assert!(matches!(
        query_fixture(json!({"error":{"code":-32603,"message":"Internal error"}})).await,
        QuotaFetchOutcome::TransientError { .. }
    ));
}

#[test]
fn reports_over_limit_zero_and_unlimited_credits() {
    for (has_limit, limit, remaining, percent) in [
        (true, Some(100.0), Some(0.0), Some(0.0)),
        (true, Some(0.0), Some(0.0), None),
        (false, None, None, None),
    ] {
        let mut payload = credits();
        payload["data"]["billingCycleReset"] = json!("invalid");
        let item = &mut payload["data"]["usageBreakdowns"][0];
        item["hasLimit"] = json!(has_limit);
        item["limit"] = json!(limit);
        let snapshot = resolved(usage(payload));
        let balance = &snapshot.balances[0];
        assert_eq!(balance.remaining, remaining);
        assert_eq!(balance.remaining_percent, percent);
        assert_eq!(balance.unlimited, !has_limit);
        assert_eq!(balance.resets_at, None);
    }
}

#[test]
fn rejects_failed_empty_and_incomplete_usage() {
    let mut no_limit = credits();
    no_limit["data"]["usageBreakdowns"][0]["limit"] = Value::Null;
    for payload in [
        json!({"success":false}),
        json!({"success":true,"data":{"usageBreakdowns":[]}}),
        no_limit,
    ] {
        assert!(matches!(
            usage(payload),
            QuotaFetchOutcome::TransientError { .. }
        ));
    }
}

#[tokio::test]
async fn hung_peer_is_reaped_on_timeout() {
    let root = tempfile::tempdir().unwrap();
    let pid = root.path().join("pid");
    let mut command = Command::new("sh");
    command
        .current_dir(root.path())
        .args(["-c", "echo $$ > pid; exec sleep 60"]);
    let result = query(command, Duration::from_secs(5)).await;
    assert!(matches!(result, QuotaFetchOutcome::Timeout { .. }));
    let pid: u32 = std::fs::read_to_string(pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(pid > 0);
    assert!(
        !std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}
