use super::*;
use crate::{AcpAgents, restrictions::SessionPolicy};
use pontia_core::SessionMode;
use serde_json::json;
use std::{
    fs,
    io::Write,
    os::unix::fs::symlink,
    process::{Command, Stdio},
};

#[test]
fn bot_profile_opens_only_guarded_writes() {
    let agents = AcpAgents::builtin();
    let custom = AcpAgents::new([("custom".into(), agents.get("grok").unwrap().clone())]);
    let policy =
        SessionPolicy::resolve(agents.registered("grok").unwrap(), SessionMode::Bot).unwrap();
    assert_eq!(policy.meta["yoloMode"], true);
    let profile = &policy.meta["agentProfile"];
    assert_eq!(profile["name"], "pontia-bot");
    assert_eq!(
        profile["tools"],
        json!(["read_file", "run_terminal_cmd", "search_replace"])
    );
    assert_eq!(
        profile["disallowedTools"],
        json!(["search_tool", "use_tool"])
    );
    assert_eq!(profile["discoverSkills"], false);
    assert!(
        SessionPolicy::resolve(custom.registered("custom").unwrap(), SessionMode::Bot).is_err()
    );
}

#[tokio::test]
async fn launch_restores_bot_files_and_requires_the_bound_hook_to_be_loaded() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("bot");
    fs::create_dir(&root).unwrap();
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    let store = pontia_agent_control::AgentControl::builder(pool, temp.path().into())
        .managed_private_root(temp.path().into())
        .build()
        .store();
    let grok = temp.path().join("grok");
    crate::test_executable::write_script(
        &grok,
        r#"
[ -z "${PONTIA_EXTERNAL_API_TOKEN+x}" ] || exit 1
case "$*" in
    'inspect --json') cat "$GROK_HOME/report" ;;
    '--trust inspect --json') cp "$GROK_HOME/granted" "$GROK_HOME/report" ;;
    *) exit 1 ;;
esac"#,
    )
    .unwrap();
    let mut launch = AcpAgents::builtin().get("grok").unwrap().launch.clone();
    launch
        .env
        .insert("PONTIA_EXTERNAL_API_TOKEN".into(), "parent".into());
    launch.command = grok.to_str().unwrap().into();
    launch
        .env
        .insert("GROK_HOME".into(), temp.path().display().to_string());
    let report = temp.path().join("report");
    let granted = temp.path().join("granted");
    let command = install_bot_files(&root).unwrap();
    let mut effective = json!({"projectRoot": null, "projectTrusted":true, "hooks":[{
        "source":{"type":"project","path":root.join(".grok/hooks")}, "event":"pre_tool_use",
        "hookType":"command","target":command,"matcher":null
    }]});
    fs::write(&report, r#"{"projectRoot":null}"#).unwrap();
    fs::write(&granted, effective.to_string()).unwrap();
    let files = [
        ".grok/config.toml",
        ".grok/hooks/bot-files.json",
        ".grok/check-files.py",
    ]
    .map(|file| (root.join(file), fs::read(root.join(file)).unwrap()));
    for (file, _) in &files {
        fs::write(file, "stale").unwrap();
    }
    configure_bot(&store, &root, &mut launch).await.unwrap();
    for (file, expected) in files {
        assert_eq!(fs::read(file).unwrap(), expected);
    }
    assert_eq!(launch.env["GROK_MANAGED_MCPS_ENABLED"], "false");
    effective["projectTrusted"] = json!(false);
    fs::write(&granted, effective.to_string()).unwrap();
    assert!(configure_bot(&store, &root, &mut launch).await.is_err());
    effective["projectTrusted"] = json!(true);
    effective["hooks"][0]["target"] = json!("other-command");
    fs::write(&granted, effective.to_string()).unwrap();
    assert!(configure_bot(&store, &root, &mut launch).await.is_err());
}

#[test]
fn installed_command_checks_every_write_against_its_own_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("bot's files");
    let outside = temp.path().join("bot's files-backup");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), "").unwrap();
    symlink(&outside, root.join("link")).unwrap();
    symlink(outside.join("file"), root.join("file-link")).unwrap();
    symlink("missing", root.join("dangling")).unwrap();
    install_bot_files(&root).unwrap();
    let hooks: Value =
        serde_json::from_slice(&fs::read(root.join(".grok/hooks/bot-files.json")).unwrap())
            .unwrap();
    let group = &hooks["hooks"]["PreToolUse"][0];
    assert!(group.get("matcher").is_none());
    assert_eq!(group["hooks"][0]["failClosed"], true);
    let command = group["hooks"][0]["command"].as_str().unwrap();
    let decision = |input: &str| {
        let mut child = Command::new("sh")
            .args(["-c", command])
            .current_dir(temp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["decision"].clone()
    };
    let edit = |path: Value| {
        json!({"cwd":root,"toolName":"search_replace","toolInputTruncated":false,
        "toolInput":{"file_path":path,"old_string":"","new_string":"text"}})
    };
    for path in [json!("new/note"), json!(root.join("note"))] {
        assert_eq!(decision(&edit(path).to_string()), "allow");
    }
    for path in [
        json!(outside.join("file")),
        json!("../outside"),
        json!("file-link"),
        json!("link/new"),
        json!("link/../new"),
        json!("dangling"),
        json!("~/note"),
        Value::Null,
    ] {
        assert_eq!(decision(&edit(path.clone()).to_string()), "deny", "{path}");
    }
    for name in ["read_file", "run_terminal_command"] {
        assert_eq!(decision(&json!({"toolName":name}).to_string()), "allow");
    }
    let valid = edit(json!("note"));
    for (field, value) in [
        ("toolName", json!("unknown")),
        ("toolInputTruncated", json!(true)),
        ("cwd", json!(outside)),
    ] {
        let mut event = valid.clone();
        event[field] = value;
        assert_eq!(decision(&event.to_string()), "deny");
    }
    let mut mixed = valid.clone();
    mixed["toolInput"]["paths"] = json!(["note", outside.join("file")]);
    assert_eq!(decision(&mixed.to_string()), "deny");
    assert_eq!(decision("invalid JSON"), "deny");
    fs::remove_file(root.join(".grok/check-files.py")).unwrap();
    assert_eq!(decision(&valid.to_string()), "deny");
}

#[test]
fn access_token_requires_a_key_and_an_expiry_on_the_same_entry() {
    use auth::AccessToken;
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("auth.json");
    let expired = "2000-01-01T00:00:00Z";
    for (entries, expected) in [
        (
            json!({"xai":{"key":"access","refresh_token":"refresh","expires_at":expired}}),
            Some(AccessToken::ExpiredRefreshable),
        ),
        (
            json!({"xai":{"key":"access","refresh_token":"refresh","expires_at":"invalid"}}),
            None,
        ),
        (
            json!({"xai":{"refresh_token":"refresh","expires_at":expired}}),
            None,
        ),
        (
            json!({"a":{"key":"access","expires_at":expired},"b":{"refresh_token":"refresh"}}),
            None,
        ),
        (
            json!({"xai":{"key":"access","refresh_token":"refresh","expires_at":"2999-01-01T00:00:00Z"}}),
            Some(AccessToken::Valid),
        ),
    ] {
        fs::write(&file, entries.to_string()).unwrap();
        assert_eq!(auth::access_token(home.path()), expected);
    }
}
