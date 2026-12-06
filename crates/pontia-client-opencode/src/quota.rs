use pontia_agent_control::client_contract::{ClientOperation, quota::*};

pub(crate) struct OpenCodeQuota;

impl ClientQuota for OpenCodeQuota {
    fn supports_quota(&self, _: &str) -> bool {
        false
    }

    fn cache_policy(&self, _: &str) -> QuotaCachePolicy {
        QuotaCachePolicy::default()
    }

    fn fetch<'a>(
        &'a self,
        _: &'a str,
        _: &'a QuotaContext<'_>,
    ) -> ClientOperation<'a, QuotaFetchOutcome> {
        Box::pin(async { Ok(query()) })
    }
}

fn query() -> QuotaFetchOutcome {
    QuotaFetchOutcome::unsupported(crate::SPEC.client_type, "default")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_agent_control::client_contract::quota::ClientQuotaState;

    #[test]
    fn opencode_quota_is_unsupported() {
        let QuotaFetchOutcome::Resolved(snapshot) = query() else {
            panic!("expected a resolved quota snapshot");
        };
        assert_eq!(snapshot.state, ClientQuotaState::Unsupported);
        assert_eq!(snapshot.client_type, "opencode");
        assert_eq!(snapshot.client_key, "default");
        assert!(snapshot.windows.is_empty());
        assert!(snapshot.balances.is_empty());
    }
}
