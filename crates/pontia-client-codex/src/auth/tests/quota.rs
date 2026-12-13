use super::*;
use pontia_agent_control::client_contract::quota::*;

impl Fixture {
    async fn fetch_quota(&self) -> QuotaFetchOutcome {
        crate::quota::fetch("default", &self.context().detection_context()).await
    }

    async fn quota_snapshot(&self) -> Box<ClientQuotaSnapshot> {
        match self.fetch_quota().await {
            QuotaFetchOutcome::Resolved(snapshot) => snapshot,
            other => panic!("expected quota snapshot, got {other:?}"),
        }
    }

    async fn subscription() -> Self {
        let fixture = Self::new().await;
        *fixture.server.account.lock().await =
            json!({"account":{"type":"chatgpt","email":"user@example.org","planType":"pro"}});
        fixture
    }
}

#[tokio::test]
async fn subscription_reads_all_metered_buckets_once() {
    let f = Fixture::subscription().await;
    let codex = json!({
        "limitName":"Codex",
        "primary":{"usedPercent":75,"windowDurationMins":300,"resetsAt":1},
        "secondary":{"usedPercent":90,"windowDurationMins":10080,"resetsAt":0},
        "credits":{"hasCredits":true,"unlimited":false,"balance":"12.50"},
        "individualLimit":{"remainingPercent":35,"resetsAt":2,"used":"65","limit":"100"}
    });
    *f.server.quota_reply.lock().await = json!({"result":{
        "ordinaryUsageAllowed":false,"rateLimits":codex,"rateLimitsByLimitId":{
            "codex":codex, "spark":{"limitName":"Spark","primary":{"usedPercent":1},"rateLimitReachedType":"rate_limit_reached"}
        }
    }});
    let snapshot = f.quota_snapshot().await;
    assert_eq!(snapshot.state, ClientQuotaState::Available);
    assert_eq!(snapshot.source, Some(QuotaSource::ActivePoll));
    assert_eq!(snapshot.usage_allowed, Some(false));
    assert_eq!(snapshot.plan.unwrap().plan.as_deref(), Some("pro"));
    let [primary, weekly, spark] = snapshot.windows.as_slice() else {
        panic!("expected three windows")
    };
    assert_eq!(primary.id, "codex:primary");
    assert!(primary.is_primary);
    assert_eq!(primary.window_seconds, Some(18000));
    assert_eq!(primary.remaining_percent, Some(25.0));
    assert_eq!(primary.used_percent, Some(75.0));
    assert_eq!(
        primary.resets_at.as_deref(),
        Some("1970-01-01T00:00:01.000Z")
    );
    assert_eq!(primary.severity, QuotaSeverity::Warning);
    assert_eq!(weekly.id, "codex:secondary");
    assert!(!weekly.is_primary);
    assert_eq!(weekly.window_seconds, Some(604800));
    assert_eq!(weekly.resets_at, None);
    assert_eq!(weekly.severity, QuotaSeverity::Critical);
    assert_eq!(spark.group.as_deref(), Some("Spark"));
    assert_eq!(spark.severity, QuotaSeverity::Exhausted);
    let [credits, cap] = snapshot.balances.as_slice() else {
        panic!("expected two balances")
    };
    assert_eq!(credits.kind, QuotaBalanceKind::Prepaid);
    assert_eq!(credits.unit, BalanceUnit::Credits);
    assert_eq!(credits.remaining, Some(12.5));
    assert_eq!(cap.kind, QuotaBalanceKind::OverageCap);
    assert_eq!(cap.remaining_percent, Some(35.0));
    assert_eq!(cap.resets_at.as_deref(), Some("1970-01-01T00:00:02.000Z"));
    let reads = f.server.requests("account/rateLimits/read").await;
    assert_eq!(reads.len(), 1);
    assert_eq!(
        reads[0]["params"],
        json!({"excludeResetCreditDetails":true})
    );
}

#[tokio::test]
async fn single_weekly_window_and_unlimited_credits() {
    let f = Fixture::subscription().await;
    *f.server.quota_reply.lock().await = json!({"result":{"rateLimits":{
        "limitId":"weekly","primary":{"usedPercent":101,"windowDurationMins":10080},
        "credits":{"hasCredits":false,"unlimited":true,"balance":null}
    }}});
    let snapshot = f.quota_snapshot().await;
    let [week] = snapshot.windows.as_slice() else {
        panic!("expected one window")
    };
    assert_eq!(week.id, "weekly:primary");
    assert!(week.is_primary);
    assert_eq!(week.window_seconds, Some(604800));
    assert_eq!(week.remaining_percent, Some(0.0));
    assert_eq!(week.used_percent, Some(100.0));
    assert_eq!(week.severity, QuotaSeverity::Exhausted);
    assert_eq!(snapshot.usage_allowed, None);
    assert!(snapshot.balances[0].unlimited);
    assert_eq!(snapshot.balances[0].remaining, None);
}

#[tokio::test]
async fn account_deadline_reports_a_quota_timeout() {
    let f = Fixture::new().await;
    let _blocked = f.server.account.lock().await;
    assert!(matches!(
        f.fetch_quota().await,
        QuotaFetchOutcome::Timeout { .. }
    ));
}

#[tokio::test]
async fn signed_out_and_api_key_skip_subscription_query() {
    let f = Fixture::new().await;
    let signed_out = f.quota_snapshot().await;
    assert_eq!(signed_out.state, ClientQuotaState::Unauthenticated);
    assert_eq!(signed_out.error_code, Some(QuotaErrorCode::Unauthenticated));
    *f.server.account.lock().await = json!({"account":{"type":"apiKey"}});
    assert_eq!(
        f.quota_snapshot().await.state,
        ClientQuotaState::NotApplicable
    );
    assert!(
        f.server
            .requests("account/rateLimits/read")
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn rpc_errors_and_malformed_quota_do_not_expose_upstream_data() {
    let f = Fixture::subscription().await;
    for reply in [
        json!({"error":{"code":-32000,"message":"Bearer sensitive","data":{"token":"sensitive"}}}),
        json!({"result":{"rateLimits":{"primary":{"usedPercent":"sensitive"}}}}),
    ] {
        *f.server.quota_reply.lock().await = reply;
        let QuotaFetchOutcome::TransientError { detail } = f.fetch_quota().await else {
            panic!("expected query failure")
        };
        assert!(!detail.contains("sensitive"));
    }
}
