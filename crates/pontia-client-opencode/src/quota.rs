use pontia_agent_control::client_contract::quota::QuotaFetchOutcome;

// Used by the quota adapter once registered.
#[allow(dead_code)]
pub(crate) fn query() -> QuotaFetchOutcome {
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
