use pontia_agent_control::client_contract::{ClientOperation, quota::*};
use std::time::Duration;

const FETCH_TIMEOUT: Duration = Duration::from_secs(8);

impl ClientQuota for crate::adapter::AcpAdapter {
    fn supports_quota(&self, key: &str) -> bool {
        matches!(key, "antigravity" | "kiro") && self.config.agents.get(key).is_some()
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
                "antigravity" | "kiro" => {
                    let agent = self.config.definition(key)?;
                    let launch = &agent.launch;
                    let Ok(Some(program)) = ctx.executable_with_path(
                        &launch.command,
                        launch.env.get("PATH").map(String::as_str),
                    ) else {
                        return Ok(QuotaFetchOutcome::TransientError {
                            detail: format!("{} executable not found", agent.name),
                        });
                    };
                    let mut command = tokio::process::Command::new(program);
                    command.env_clear().envs(ctx.vars).envs(&launch.env);
                    if key == "kiro" {
                        command.args(&launch.args);
                        crate::kiro::quota::query(command, FETCH_TIMEOUT).await
                    } else {
                        crate::antigravity::quota::query(command, FETCH_TIMEOUT).await
                    }
                }
                "grok" => query_grok(),
                _ => QuotaFetchOutcome::unsupported(crate::SPEC.client_type, key),
            })
        })
    }
}

fn query_grok() -> QuotaFetchOutcome {
    QuotaFetchOutcome::unsupported(crate::SPEC.client_type, "grok")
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
}
