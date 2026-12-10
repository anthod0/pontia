#[path = "../test-support/executable.rs"]
mod test_executable;

use pontia_agent_control::client_contract::ClientConfiguration;
use pontia_client_acp::{AcpAgents, configuration::AcpConfiguration};
use serde_json::json;

#[test]
fn builtin_launch_and_management_settings() {
    let configuration = AcpConfiguration::new(AcpAgents::builtin());
    assert_eq!(configuration.keys(), ["antigravity", "grok", "kiro"]);
    assert_eq!(
        configuration.resolve("grok").unwrap(),
        json!({"name":"Grok Build","command":"grok","args":["agent","stdio"],"env":{}})
    );
    assert_eq!(
        configuration.resolve("antigravity").unwrap(),
        json!({"name":"Antigravity","command":"agy","args":["acp"],"env":{}})
    );
    assert_eq!(
        configuration.resolve("kiro").unwrap(),
        json!({"name":"Kiro","command":"kiro-cli","args":["acp","--agent-engine=v3"],"env":{}})
    );
    assert!(configuration.resolve("unknown").is_err());
    for key in [".", "..", ""] {
        assert!(configuration.key(&json!({"acp_agent_id":key})).is_err());
        assert!(configuration.resolve(key).is_err());
    }
}

#[test]
fn acp_validates_fixture_execution_modes() {
    let agents = AcpAgents::builtin();
    let mut other = agents.get("grok").unwrap().clone();
    other.restricted_execution = None;
    let configuration = AcpConfiguration::new(AcpAgents::new([
        (
            "fixture-restricted".into(),
            agents.get("grok").unwrap().clone(),
        ),
        ("fixture-default".into(), other),
    ]));
    use pontia_core::SessionMode::{Bot, Default, Restricted, Yolo};
    for mode in [Default, Restricted, Yolo] {
        assert!(configuration.supports_mode("fixture-restricted", mode));
        assert_eq!(
            configuration.supports_mode("fixture-default", mode),
            mode == Default
        );
    }
    assert!(!configuration.supports_mode("fixture-default", Bot));
    let builtin = AcpConfiguration::new(AcpAgents::builtin());
    assert!(builtin.supports_mode("kiro", Bot));
    for key in builtin.keys() {
        for mode in [Default, Restricted, Yolo] {
            assert!(builtin.supports_mode(&key, mode));
        }
    }
}

#[tokio::test]
async fn directory_trust_runs_grok_only_for_the_selected_root() {
    use pontia_agent_control::{agent_clients::AgentClientService, clients::ClientRegistry};
    use std::{fs, sync::Arc};

    let root = tempfile::tempdir().unwrap();
    let selected = root.path().join("project with spaces");
    let child = selected.join("child");
    fs::create_dir_all(&child).unwrap();
    let executable = root.path().join("grok");
    test_executable::write_script(
        &executable,
        r#"case "$*" in
    'inspect --json') cat inspection.json ;;
    '--trust inspect --json') echo granted > decision ;;
    *) exit 1 ;;
esac
"#,
    )
    .unwrap();

    let builtin = AcpAgents::builtin();
    let agents = AcpAgents::new(builtin.ids().map(|key| {
        let mut agent = builtin.get(key).unwrap().clone();
        agent.launch.command = executable.display().to_string();
        (key.into(), agent)
    }));
    let mut entry = pontia_client_acp::registration();
    entry.configuration = Some(Arc::new(AcpConfiguration::new(agents)));
    let mut registry = ClientRegistry::default();
    registry.register(entry);
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
    let clients = AgentClientService::new(pool, registry);
    for key in ["kiro", "antigravity"] {
        clients.save("acp", key, true).await.unwrap();
    }
    clients.save("acp", "grok", false).await.unwrap();
    clients.trust_directory(&selected).await.unwrap();
    clients.save("acp", "grok", true).await.unwrap();

    let report = json!({"projectRoot": selected.canonicalize().unwrap()}).to_string();
    fs::write(child.join("inspection.json"), &report).unwrap();
    let error = clients
        .trust_directory(&child)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains(selected.to_str().unwrap()));
    assert!(!child.join("decision").exists());

    fs::write(selected.join("inspection.json"), "{}").unwrap();
    assert!(clients.trust_directory(&selected).await.is_err());
    assert!(!selected.join("decision").exists());
    fs::write(selected.join("inspection.json"), report).unwrap();
    clients.trust_directory(&selected.join(".")).await.unwrap();
    assert_eq!(
        fs::read_to_string(selected.join("decision")).unwrap(),
        "granted\n"
    );
    assert!(clients.trust_directory(&executable).await.is_err());
}
