use pontia_agent_control::client_contract::{ClientOperation, quota::*};
use std::time::Duration;

const FETCH_TIMEOUT: Duration = Duration::from_secs(8);

impl ClientQuota for crate::adapter::AcpAdapter {
    fn supports_quota(&self, key: &str) -> bool {
        key == "antigravity" && self.config.agents.get(key).is_some()
    }

    fn cache_policy(&self, _: &str) -> QuotaCachePolicy {
        QuotaCachePolicy {
            fetch_timeout: FETCH_TIMEOUT,
            ..Default::default()
        }
    }

    fn fetch<'a>(
        &'a self,
        key: &'a str,
        ctx: &'a QuotaContext<'_>,
    ) -> ClientOperation<'a, QuotaFetchOutcome> {
        Box::pin(async move {
            Ok(match key {
                "antigravity" => {
                    let launch = &self.config.definition(key)?.launch;
                    let Ok(Some(program)) = ctx.executable_with_path(
                        &launch.command,
                        launch.env.get("PATH").map(String::as_str),
                    ) else {
                        return Ok(QuotaFetchOutcome::TransientError {
                            detail: "Antigravity executable not found".into(),
                        });
                    };
                    let mut command = tokio::process::Command::new(program);
                    command.env_clear().envs(ctx.vars).envs(&launch.env);
                    crate::antigravity::quota::query(command, FETCH_TIMEOUT).await
                }
                "grok" => query_grok(),
                "kiro" => query_kiro(),
                _ => QuotaFetchOutcome::unsupported(crate::SPEC.client_type, key),
            })
        })
    }
}

fn query_grok() -> QuotaFetchOutcome {
    QuotaFetchOutcome::unsupported(crate::SPEC.client_type, "grok")
}

fn query_kiro() -> QuotaFetchOutcome {
    QuotaFetchOutcome::unsupported(crate::SPEC.client_type, "kiro")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_agent_control::client_contract::quota::ClientQuotaState;

    #[test]
    fn grok_quota_is_unsupported() {
        let QuotaFetchOutcome::Resolved(snapshot) = query_grok() else {
            panic!("expected a resolved quota snapshot");
        };
        assert_eq!(snapshot.state, ClientQuotaState::Unsupported);
        assert_eq!(snapshot.client_type, "acp");
        assert_eq!(snapshot.client_key, "grok");
        assert!(snapshot.windows.is_empty());
        assert!(snapshot.balances.is_empty());
    }

    #[test]
    fn kiro_quota_is_unsupported() {
        let QuotaFetchOutcome::Resolved(snapshot) = query_kiro() else {
            panic!("expected a resolved quota snapshot");
        };
        assert_eq!(snapshot.state, ClientQuotaState::Unsupported);
        assert_eq!(snapshot.client_type, "acp");
        assert_eq!(snapshot.client_key, "kiro");
        assert!(snapshot.windows.is_empty());
        assert!(snapshot.balances.is_empty());
    }
}
