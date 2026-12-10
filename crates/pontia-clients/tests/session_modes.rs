use pontia_agent_control::SessionMode;

#[test]
fn all_builtin_clients_support_bot_and_restricted_modes() {
    let registry = pontia_clients::registration();
    for (client, key) in [
        ("pi", "default"),
        ("codex", "default"),
        ("claude-agent", "default"),
        ("opencode", "default"),
        ("acp", "antigravity"),
        ("acp", "grok"),
        ("acp", "kiro"),
    ] {
        let config = registry
            .get(client)
            .unwrap()
            .configuration
            .as_ref()
            .unwrap();
        assert!(
            config.supports_mode(key, SessionMode::Bot),
            "{client}/{key}"
        );
        assert!(
            config.supports_mode(key, SessionMode::Restricted),
            "{client}/{key}"
        );
    }
}
