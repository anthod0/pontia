use pontia_agent_control::SessionMode;

#[test]
fn builtin_bot_clients_offer_restricted_fallback_until_their_write_guard_is_installed() {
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
        assert_eq!(
            config.supports_mode(key, SessionMode::Bot),
            matches!(client, "pi" | "claude-agent" | "codex" | "opencode")
                || matches!((client, key), ("acp", "kiro" | "antigravity")),
            "{client}/{key}"
        );
        assert!(
            config.supports_mode(key, SessionMode::Restricted),
            "{client}/{key}"
        );
    }
}
