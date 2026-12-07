use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn probe_modes() {
    for managed in [false, true] {
        assert_eq!(enabled(None, managed), managed);
        assert_eq!(enabled(Some("auto"), managed), managed);
        assert!(enabled(Some("always"), managed));
        assert!(!enabled(Some("off"), managed));
    }
}

#[test]
fn framed_environment_preserves_service_values_and_filters_shell_state() {
    let bytes = b"rc noise\n\0frame\0PATH=/shell:/shared:/shell\0A=a=b\nc\0EXPLICIT=shell\0TERM=x\0SHLVL=2\0TMUX_PANE=x\0__MISE_DIFF=x\0PONTIA_HOME=x\0FNM_MULTISHELL_PATH=x\0invalid-name=x\0frame\0trailing";
    let delta = parse(bytes, "frame", |key| match key {
        "PATH" => Some("/shared:/service".into()),
        "EXPLICIT" => Some("".into()),
        _ => None,
    })
    .unwrap();
    assert_eq!(
        delta,
        [
            ("A".into(), "a=b\nc".into()),
            ("PATH".into(), "/shell:/shared:/service".into())
        ]
        .into()
    );
    assert!(parse(b"rc\0frame\0A=partial\0", "frame", |_| None).is_none());
}

#[test]
fn fnm_bin_survives_removal_of_multishell_link() {
    let root = tempfile::tempdir().unwrap();
    let version = root.path().join("versions/node");
    std::fs::create_dir_all(version.join("bin")).unwrap();
    let links = root.path().join("fnm_multishells");
    std::fs::create_dir(&links).unwrap();
    let link = links.join("123");
    std::os::unix::fs::symlink(&version, &link).unwrap();
    let path = merged_path(link.join("bin").as_os_str(), None);
    std::fs::remove_file(link).unwrap();
    assert_eq!(path, version.join("bin").canonicalize().unwrap());
}

#[test]
fn hung_interactive_shell_is_killed_before_login_retry() {
    let root = tempfile::tempdir().unwrap();
    let shell = root.path().join("shell");
    let printer = root.path().join("printer");
    std::fs::write(
        &shell,
        r#"#!/bin/sh
cd "$(dirname "$0")"
if [ "$2" = "-i" ]; then
    (sleep 0.5 && touch survived) &
    wait
else
    printf 'login noise'
    eval "$3"
fi
"#,
    )
    .unwrap();
    std::fs::write(
        &printer,
        r#"#!/bin/sh
printf '\0%s\0PROBE_TEST_RESULT=login\0%s\0' "$2" "$2"
"#,
    )
    .unwrap();
    for file in [&shell, &printer] {
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let delta = probe_shell(
        Some(shell.as_os_str()),
        &printer,
        [Duration::from_millis(100), Duration::from_secs(1)],
    )
    .unwrap();
    assert_eq!(delta["PROBE_TEST_RESULT"], "login");
    std::thread::sleep(Duration::from_millis(550));
    assert!(!root.path().join("survived").exists());
}
