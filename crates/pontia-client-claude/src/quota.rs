use std::{process::Stdio, time::Duration};

use pontia_agent_control::client_contract::{ClientOperation, quota::*};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const POLICY: QuotaCachePolicy = QuotaCachePolicy {
    ttl: Duration::from_secs(300),
    manual_cooldown: Duration::from_secs(60),
    fetch_timeout: Duration::from_secs(15),
};

impl ClientQuota for crate::Adapter {
    fn supports_quota(&self, key: &str) -> bool {
        key == "default"
    }

    fn cache_policy(&self, _: &str) -> QuotaCachePolicy {
        POLICY
    }

    fn fetch<'a>(
        &'a self,
        key: &'a str,
        ctx: &'a QuotaContext<'_>,
    ) -> ClientOperation<'a, QuotaFetchOutcome> {
        Box::pin(async move {
            if !self.supports_quota(key) {
                return Ok(resolved(snapshot(key, ClientQuotaState::Unsupported)));
            }
            let Ok(host) = self.script(ctx.pontia_home) else {
                return Ok(transient("Claude Code usage host is unavailable"));
            };
            let node = ctx
                .vars
                .get("PONTIA_CLAUDE_NODE_PATH")
                .map(String::as_str)
                .unwrap_or("node");
            let Ok(Some(node)) = ctx.executable(node) else {
                return Ok(transient("Claude Code usage host requires Node.js"));
            };
            let command = tokio::process::Command::new(node)
                .arg(host)
                .arg("usage")
                .env_clear()
                .envs(ctx.vars)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output();
            Ok(
                match tokio::time::timeout(POLICY.fetch_timeout, command).await {
                    Ok(Ok(out)) if out.status.success() => parse(key, &out.stdout),
                    Err(_) => transient("Claude Code usage query timed out"),
                    _ => transient("Claude Code usage host failed"),
                },
            )
        })
    }
}

fn transient(detail: &str) -> QuotaFetchOutcome {
    QuotaFetchOutcome::TransientError {
        detail: detail.into(),
    }
}

fn snapshot(key: &str, state: ClientQuotaState) -> ClientQuotaSnapshot {
    let now = quota_reset_at(pontia_core::time::utc_now()).expect("current time is after epoch");
    ClientQuotaSnapshot {
        client_type: crate::spec::SPEC.client_type.into(),
        client_key: key.into(),
        state,
        plan: None,
        usage_allowed: None,
        windows: Vec::new(),
        balances: Vec::new(),
        source: Some(QuotaSource::ActivePoll),
        fetched_at: (state == ClientQuotaState::Available).then(|| now.clone()),
        checked_at: now,
        stale: false,
        next_refresh_at: None,
        detail: None,
    }
}

fn resolved(value: ClientQuotaSnapshot) -> QuotaFetchOutcome {
    QuotaFetchOutcome::Resolved(Box::new(value))
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Error {
        error: String,
    },
    Usage {
        rate_limits_available: bool,
        subscription_type: Option<String>,
        rate_limits: Option<Box<Limits>>,
    },
}

#[derive(Deserialize)]
struct Limits {
    five_hour: Option<Window>,
    seven_day: Option<Window>,
    seven_day_sonnet: Option<Window>,
    seven_day_opus: Option<Window>,
    seven_day_oauth_apps: Option<Window>,
    #[serde(default)]
    model_scoped: Vec<ModelWindow>,
    extra_usage: Option<ExtraUsage>,
}

#[derive(Deserialize)]
struct ModelWindow {
    display_name: String,
    #[serde(flatten)]
    window: Window,
}

#[derive(Deserialize)]
struct Window {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

impl Window {
    fn normalize(self, id: &str, label: &str, scope: Option<&str>) -> QuotaWindow {
        let primary = id == "five_hour";
        let used = self.utilization.map(|v| v.clamp(0.0, 100.0));
        let severity = match used {
            Some(100.0) => QuotaSeverity::Exhausted,
            Some(v) if v >= 90.0 => QuotaSeverity::Critical,
            Some(v) if v >= 75.0 => QuotaSeverity::Warning,
            _ => QuotaSeverity::Normal,
        };
        QuotaWindow {
            id: id.into(),
            label: label.into(),
            group: None,
            scope: scope.map(str::to_owned),
            window_seconds: Some(if primary { 5 * 3600 } else { 7 * 86400 }),
            remaining_percent: used.map(|v| 100.0 - v),
            used_percent: used,
            resets_at: self
                .resets_at
                .and_then(|s| OffsetDateTime::parse(&s, &Rfc3339).ok())
                .and_then(quota_reset_at),
            severity,
            is_primary: primary,
        }
    }
}

#[derive(Deserialize)]
struct ExtraUsage {
    is_enabled: bool,
    monthly_limit: Option<f64>,
    used_credits: Option<f64>,
    utilization: Option<f64>,
    currency: Option<String>,
}

impl ExtraUsage {
    fn normalize(self) -> QuotaBalance {
        QuotaBalance {
            id: "extra_usage".into(),
            label: "Extra usage".into(),
            kind: QuotaBalanceKind::OverageCap,
            unit: BalanceUnit::Currency,
            currency: self.currency.map(|s| s.to_ascii_uppercase()),
            remaining: self
                .monthly_limit
                .zip(self.used_credits)
                .map(|(limit, used)| (limit - used).max(0.0) / 100.0),
            used: self.used_credits.map(|v| v / 100.0),
            limit: self.monthly_limit.map(|v| v / 100.0),
            remaining_percent: self.utilization.map(|v| (100.0 - v).clamp(0.0, 100.0)),
            enabled: self.is_enabled,
            unlimited: false,
            resets_at: None,
        }
    }
}

fn parse(key: &str, bytes: &[u8]) -> QuotaFetchOutcome {
    let (limits, plan) = match serde_json::from_slice::<Reply>(bytes) {
        Ok(Reply::Error { error }) => {
            return match error.as_str() {
                "unauthenticated" => resolved(snapshot(key, ClientQuotaState::Unauthenticated)),
                "unsupported" => resolved(snapshot(key, ClientQuotaState::Unsupported)),
                "rate_limited" => QuotaFetchOutcome::RateLimited {
                    retry_after: None,
                    detail: Some("Claude Code usage query was rate limited".into()),
                },
                _ => transient("Claude Code usage query failed"),
            };
        }
        Ok(Reply::Usage {
            rate_limits_available: false,
            ..
        }) => return resolved(snapshot(key, ClientQuotaState::NotApplicable)),
        Ok(Reply::Usage {
            rate_limits: Some(limits),
            subscription_type,
            ..
        }) => (limits, subscription_type),
        _ => return transient("Claude Code usage response has no readable quota"),
    };
    let mut result = snapshot(key, ClientQuotaState::Available);
    result.plan = plan.map(|plan| QuotaPlanInfo {
        plan: Some(plan),
        account_label: None,
    });
    for (window, id, label, scope) in [
        (limits.five_hour, "five_hour", "5 hours", None),
        (limits.seven_day, "seven_day", "7 days", None),
        (
            limits.seven_day_sonnet,
            "seven_day_sonnet",
            "Sonnet",
            Some("Sonnet"),
        ),
        (
            limits.seven_day_opus,
            "seven_day_opus",
            "Opus",
            Some("Opus"),
        ),
        (
            limits.seven_day_oauth_apps,
            "seven_day_oauth_apps",
            "OAuth apps",
            Some("OAuth apps"),
        ),
    ] {
        if let Some(window) = window {
            result.windows.push(window.normalize(id, label, scope));
        }
    }
    for model in limits.model_scoped {
        let name = model.display_name;
        result.windows.push(model.window.normalize(
            &format!("model_scoped:{name}"),
            &name,
            Some(&name),
        ));
    }
    if let Some(extra) = limits.extra_usage {
        result.balances.push(extra.normalize());
    }
    resolved(result)
}

#[cfg(test)]
mod tests;
