use pontia_agent_control::client_contract::quota::QuotaFetchOutcome;

// Used by the quota adapter once registered.
#[allow(dead_code)]
pub(crate) fn query_grok() -> QuotaFetchOutcome {
    QuotaFetchOutcome::unsupported(crate::SPEC.client_type, "grok")
}

// Used by the quota adapter once registered.
#[allow(dead_code)]
pub(crate) fn query_kiro() -> QuotaFetchOutcome {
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
