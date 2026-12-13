use super::install_bot_files;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::symlink,
    process::{Command, Stdio},
};

#[test]
fn installed_hook_checks_the_bound_root_and_denies_invalid_calls() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("alice's bot");
    let outside = temp.path().join("alice's bot-backup");
    fs::create_dir(&root).unwrap();
    fs::create_dir_all(outside.join("nested")).unwrap();
    fs::write(outside.join("file"), "").unwrap();
    fs::write(root.join("note"), "").unwrap();
    symlink(outside.join("file"), root.join("file-link")).unwrap();
    symlink(outside.join("nested"), root.join("dir-link")).unwrap();
    fs::create_dir_all(root.join("deep/nested")).unwrap();
    symlink(root.join("deep/nested"), root.join("inside-link")).unwrap();
    symlink("missing", root.join("dangling")).unwrap();
    symlink("loop", root.join("loop")).unwrap();
    install_bot_files(&root).unwrap();

    let hooks: Value =
        serde_json::from_slice(&fs::read(root.join(".agents/hooks.json")).unwrap()).unwrap();
    let hook = &hooks["bot-files"]["PreToolUse"][0];
    assert_eq!(hook["matcher"], "*");
    let command = hook["hooks"][0]["command"].as_str().unwrap();
    let decision = |payload: &str| {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(temp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["decision"].clone()
    };
    let call = |name: &str, cwd: &std::path::Path, path: Value| {
        decision(&json!({"cwd": cwd, "toolCall": {"name":name, "args":{"Path":path}}}).to_string())
    };
    for tool in ["write_file", "edit_file"] {
        for path in [json!("new/nested/file"), json!(root.join("note"))] {
            assert_eq!(call(tool, &root, path), "auto_approve");
        }
        for path in [
            json!(outside.join("file")),
            json!("../other"),
            json!("file-link"),
            json!("dir-link/new"),
            json!("dir-link/../new"),
            json!("inside-link/../../outside"),
            json!("~/note"),
            json!("dangling"),
            json!("loop"),
            json!("note/../new"),
            json!(""),
            Value::Null,
        ] {
            assert_eq!(call(tool, &root, path.clone()), "deny", "{tool} {path}");
        }
        assert_eq!(call(tool, &outside, json!("file")), "deny");
    }
    for tool in ["read_file", "run_command"] {
        assert_eq!(
            call(tool, &root, json!(outside.join("file"))),
            "auto_approve"
        );
    }
    assert_eq!(call("unknown", &root, json!("note")), "deny");
    assert_eq!(decision("invalid json"), "deny");
    fs::remove_file(root.join(".agents/pontia-check-files.py")).unwrap();
    assert_eq!(call("write_file", &root, json!("note")), "deny");
}
