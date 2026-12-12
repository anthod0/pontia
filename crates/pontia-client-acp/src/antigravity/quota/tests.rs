use super::*;

async fn run(script: &str, limit: Duration) -> QuotaFetchOutcome {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("agy");
    let script =
        format!("[ \"$#\" = 2 ] && [ \"$1\" = usage ] && [ \"$2\" = --json ] || exit 64\n{script}");
    crate::test_executable::write_script(&path, &script).unwrap();
    let mut command = Command::new(path);
    command.env_clear().current_dir(root.path());
    query(command, limit).await
}

const LIMIT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn maps_grouped_windows_with_valid_epoch_missing_and_null_reset_times() {
    let payload = r#"{"command":{"data":{"groups":[
        {"name":"Gemini Models","buckets":[
            {"id":"gemini-weekly","name":"Weekly","window":"weekly","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"},
            {"id":"gemini-5h","name":"Five hours","window":"5h","remaining_fraction":0.25,"reset_time":"2026-12-01T13:00:00.123+01:00"}]},
        {"name":"Claude and GPT models","buckets":[
            {"id":"3p-weekly","name":"Weekly","window":"weekly","remaining_fraction":0},
            {"id":"3p-5h","name":"Five hours","window":"5h","remaining_fraction":0.1,"reset_time":null}]}
    ]}}}"#;
    let QuotaFetchOutcome::Resolved(s) = run(&format!("echo '{payload}'"), LIMIT).await else {
        panic!("expected a quota snapshot")
    };
    assert_eq!(s.state, ClientQuotaState::Available);
    assert_eq!((&*s.client_type, &*s.client_key), ("acp", "antigravity"));
    assert_eq!(s.source, Some(QuotaSource::ActivePoll));
    assert_eq!(s.fetched_at.as_ref(), Some(&s.checked_at));
    let [weekly, short, exhausted, critical] = &s.windows[..] else {
        panic!("expected four windows")
    };
    assert_eq!(weekly.remaining_percent, Some(100.0));
    assert_eq!(weekly.used_percent, Some(0.0));
    assert_eq!(weekly.severity, QuotaSeverity::Normal);
    assert_eq!(weekly.resets_at, None);
    assert_eq!(weekly.window_seconds, Some(604_800));
    assert_eq!((&*short.id, &*short.label), ("gemini-5h", "Five hours"));
    assert_eq!(short.group.as_deref(), Some("Gemini Models"));
    assert_eq!(short.window_seconds, Some(18_000));
    assert_eq!(
        (short.remaining_percent, short.used_percent),
        (Some(25.0), Some(75.0))
    );
    assert_eq!(short.resets_at.as_deref(), Some("2026-12-01T12:00:00.123Z"));
    assert_eq!(short.severity, QuotaSeverity::Warning);
    assert!(short.is_primary);
    assert!(!weekly.is_primary && !critical.is_primary && !exhausted.is_primary);
    assert_eq!(exhausted.group.as_deref(), Some("Claude and GPT models"));
    assert_eq!(exhausted.severity, QuotaSeverity::Exhausted);
    assert_eq!(exhausted.resets_at, None);
    assert_eq!(critical.resets_at, None);
    assert_eq!(critical.severity, QuotaSeverity::Critical);
}

#[tokio::test]
async fn signed_out_is_a_resolved_state() {
    let QuotaFetchOutcome::Resolved(s) = run(
        "echo 'Error: authentication required. Run agy to log in. secret42' >&2; exit 1",
        LIMIT,
    )
    .await
    else {
        panic!("expected a signed-out snapshot")
    };
    assert_eq!(s.state, ClientQuotaState::Unauthenticated);
    assert!(s.windows.is_empty());
    assert!(s.fetched_at.is_none());
    assert!(!serde_json::to_string(&s).unwrap().contains("secret42"));
}

#[tokio::test]
async fn missing_executable_is_transient() {
    let root = tempfile::tempdir().unwrap();
    assert!(matches!(
        query(Command::new(root.path().join("missing")), LIMIT).await,
        QuotaFetchOutcome::TransientError { .. }
    ));
}

#[tokio::test]
async fn stops_waiting_when_the_deadline_expires() {
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        run("exec /bin/sleep 30", Duration::from_millis(50)),
    )
    .await
    .unwrap();
    assert!(matches!(result, QuotaFetchOutcome::TransientError { .. }));
}

#[tokio::test]
async fn failed_command_and_invalid_payload_never_expose_cli_output() {
    for script in [
        "echo 'secret42' >&2; echo 'secret42'; exit 1",
        "echo 'secret42'",
        r#"echo '{"command":{"data":{"groups":[{"name":"secret42","buckets":[{}]}]}}}'"#,
        r#"echo '{"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[
            {"id":"gemini-5h","name":"Five hours","window":"5h","remaining_fraction":0.25,"reset_time":"secret42"}
        ]}]}}}'"#,
    ] {
        let QuotaFetchOutcome::TransientError { detail } = run(script, LIMIT).await else {
            panic!("expected a transient failure")
        };
        assert!(!detail.contains("secret42"));
    }
}
