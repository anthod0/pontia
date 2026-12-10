#![cfg(unix)]

use std::{fs, os::unix::fs::symlink, path::PathBuf};

use pontia_core::bot_write_guard::WriteGuardRoot;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    root: Option<String>,
    base: Option<String>,
    paths: Vec<String>,
    allowed: Option<Vec<String>>,
    reason: Option<String>,
}

#[test]
fn shared_write_guard_cases() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let root = parent.join("alice");
    for directory in ["alice/sub", "bob/sub", "alice-backup"] {
        fs::create_dir_all(parent.join(directory)).unwrap();
    }
    for file in ["alice/file", "bob/file", "alice-backup/file"] {
        fs::write(parent.join(file), "").unwrap();
    }
    for (name, target) in [
        ("file-link", "../bob/file"),
        ("dir-link", "../bob/sub"),
        ("dangling", "missing"),
        ("cycle", "cycle"),
        ("internal", "sub"),
        ("internal-file", "file"),
    ] {
        symlink(target, root.join(name)).unwrap();
    }
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("fixtures/bot-write-guard.json")).unwrap();
    for case in cases {
        let base = root.join(case.base.as_deref().unwrap_or(""));
        let targets: Vec<PathBuf> = case
            .paths
            .iter()
            .map(|p| p.replace("$root", root.to_str().unwrap()).into())
            .collect();
        let result = WriteGuardRoot::open(&parent.join(case.root.as_deref().unwrap_or("alice")))
            .and_then(|guard| guard.check_all(&base, targets.iter().map(PathBuf::as_path)));
        match result {
            Ok(paths) => assert_eq!(
                paths,
                case.allowed
                    .unwrap()
                    .iter()
                    .map(|p| root.join(p))
                    .collect::<Vec<_>>(),
                "{}",
                case.name
            ),
            Err(reason) => assert_eq!(Some(format!("{reason:?}")), case.reason, "{}", case.name),
        }
    }
}

#[test]
fn bot_mode_requires_approval_policy() {
    use pontia_core::SessionMode::*;
    for (mode, bypasses) in [
        (Default, false),
        (Bot, false),
        (Yolo, true),
        (Restricted, true),
    ] {
        assert_eq!(mode.bypasses_approvals(), bypasses);
    }
}
