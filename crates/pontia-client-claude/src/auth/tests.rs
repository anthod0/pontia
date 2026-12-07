use std::{collections::HashMap, fs, os::unix::fs::PermissionsExt, sync::Arc, time::Duration};

use pontia_agent_control::client_contract::auth::{
    AuthErrorCode, AuthFlowUpdate, AuthInput, AuthSessionState, AuthStep, CallbackRelayMode,
};
use tokio::sync::mpsc;

use super::*;

static COMMAND_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Fixture {
    root: tempfile::TempDir,
    auth: ClaudeAuth,
}

impl Fixture {
    fn new(script: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("claude");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            root,
            auth: ClaudeAuth::new(None),
        }
    }

    fn context(&self) -> AuthContext {
        AuthContext {
            pontia_home: self.root.path().join("pontia"),
            vars: Arc::new(HashMap::from([
                (
                    "PATH".into(),
                    self.root.path().as_os_str().to_string_lossy().into_owned(),
                ),
                (
                    "CLAUDE_CONFIG_DIR".into(),
                    self.root.path().as_os_str().to_string_lossy().into_owned(),
                ),
            ])),
        }
    }

    async fn login(&self, method: &str) -> (AuthFlowHandle, mpsc::Receiver<AuthFlowUpdate>) {
        let (sender, events) = mpsc::channel(8);
        let handle = self
            .auth
            .start_login(
                "default",
                method,
                Default::default(),
                &self.context(),
                AuthEventSink::new(sender),
            )
            .await
            .unwrap();
        (handle, events)
    }

    async fn status(&self) -> ClientAuthStatus {
        let _guard = COMMAND_LOCK.lock().await;
        self.auth.status("default", &self.context()).await.unwrap()
    }
}

#[test]
fn registration_manages_the_default_account() {
    let auth = crate::registration().auth.unwrap();
    assert!(auth.supports_auth("default"));
    assert!(!auth.supports_auth("other"));
}

#[tokio::test]
async fn reports_authenticated_account_from_stdout_json() {
    let fixture = Fixture::new(
        r#"printf '%s' '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"user@example.com","orgName":"Example Org","subscriptionType":"max"}'"#,
    );
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Authenticated);
    assert_eq!(status.methods.len(), 2);
    assert!(status.supports_logout);
    assert_eq!(
        status.account,
        Some(AuthAccountInfo {
            label: Some("user@example.com".into()),
            plan: Some("max".into()),
            provider: Some("firstParty".into()),
            workspace: Some("Example Org".into()),
            expires_at: None,
        })
    );
}

#[tokio::test]
async fn accepts_alternate_optional_account_fields() {
    let fixture = Fixture::new(
        r#"printf '%s' '{"logged_in":true,"authMethod":"apiKey","org":"Example","subscription":"team"}'"#,
    );
    let account = fixture.status().await.account.unwrap();
    assert_eq!(account.label.as_deref(), Some("Example"));
    assert_eq!(account.plan.as_deref(), Some("team"));
    assert_eq!(account.provider.as_deref(), Some("apiKey"));
    assert_eq!(account.workspace.as_deref(), Some("Example"));
}

#[tokio::test]
async fn reports_unauthenticated_from_stdout_json() {
    let fixture = Fixture::new(r#"printf '%s' '{"loggedIn":false}'; exit 1"#);
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Unauthenticated);
    assert!(status.account.is_none());
    assert_eq!(status.methods.len(), 2);
    assert!(status.supports_logout);
}

#[tokio::test]
async fn invalid_json_is_unknown() {
    let fixture = Fixture::new("printf '%s' 'not json'");
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Unknown);
    assert!(status.account.is_none());
}

#[tokio::test]
async fn command_failure_is_unknown() {
    let fixture = Fixture::new("exit 7");
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Unknown);
    assert!(status.account.is_none());
}

#[tokio::test]
async fn command_timeout_is_unknown() {
    let mut fixture = Fixture::new("exec /bin/sleep 60");
    fixture.auth.status_timeout = Duration::from_millis(20);
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Unknown);
    assert!(status.account.is_none());
}

#[tokio::test]
async fn invokes_status_without_stdin_or_a_tty() {
    let fixture = Fixture::new(
        r#"printf '%s\n' "$@" > "$CLAUDE_CONFIG_DIR/args"
if [ -t 0 ] || IFS= read -r line; then exit 9; fi
printf '%s' '{"loggedIn":false}'"#,
    );
    let status = fixture.status().await;
    assert_eq!(status.state, AuthState::Unauthenticated);
    assert_eq!(
        fs::read_to_string(fixture.root.path().join("args")).unwrap(),
        "auth\nstatus\n--json\n"
    );
}

async fn next(events: &mut mpsc::Receiver<AuthFlowUpdate>) -> AuthFlowUpdate {
    tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn advertised_logins_exchange_the_pasted_code_then_logout() {
    let fixture = Fixture::new(
        r#"
case "$*" in
  "auth status --json")
    if [ -f "$CLAUDE_CONFIG_DIR/signed-in" ]; then echo '{"loggedIn":true}'; else echo '{"loggedIn":false}'; exit 1; fi ;;
  "auth login --claudeai"|"auth login --console")
    [ "$BROWSER" = /bin/false ] || exit 5
    echo "If the browser didn't open, visit: https://claude.com/cai/oauth/authorize?method=$3"
    printf 'Paste code here if prompted > '
    IFS= read -r code && [ "$code" = 'fixture#state' ] || exit 2
    : > "$CLAUDE_CONFIG_DIR/signed-in" ;;
  "auth logout") /bin/rm "$CLAUDE_CONFIG_DIR/signed-in" ;;
  *) exit 3 ;;
esac"#,
    );
    let status = fixture.status().await;
    for (method, flag) in status.methods.iter().zip(["--claudeai", "--console"]) {
        assert_eq!(method.kind, AuthMethodKind::OAuthCodePaste);
        assert!(method.remote_compatible);
        assert_eq!(method.recommended, flag == "--claudeai");
        let (handle, mut events) = fixture.login(&method.id).await;
        let AuthFlowUpdate::Step {
            state: AuthSessionState::AwaitingUser,
            step:
                AuthStep::BrowserRedirect {
                    auth_url,
                    relay_mode: CallbackRelayMode::PasteAuthCode,
                    ..
                },
            ..
        } = next(&mut events).await
        else {
            panic!("expected code-paste step")
        };
        assert_eq!(
            auth_url,
            format!("https://claude.com/cai/oauth/authorize?method={flag}")
        );
        handle
            .input
            .as_ref()
            .unwrap()
            .send(AuthInput::AuthCode {
                code: "fixture#state".into(),
            })
            .await
            .unwrap();
        assert!(matches!(
            next(&mut events).await,
            AuthFlowUpdate::Step {
                state: AuthSessionState::Completing,
                ..
            }
        ));
        assert!(matches!(next(&mut events).await, AuthFlowUpdate::Completed));
        assert_eq!(fixture.status().await.state, AuthState::Authenticated);
        fixture
            .auth
            .logout("default", None, &fixture.context())
            .await
            .unwrap();
        assert_eq!(fixture.status().await.state, AuthState::Unauthenticated);
    }
}

#[tokio::test]
async fn cancel_reaps_the_login_process() {
    let fixture = Fixture::new(
        r#"
echo $$ > "$CLAUDE_CONFIG_DIR/pid"
echo 'https://platform.claude.com/oauth/authorize?state=fixture'
exec /bin/sleep 60"#,
    );
    let (handle, mut events) = fixture.login(CONSOLE).await;
    assert!(matches!(
        next(&mut events).await,
        AuthFlowUpdate::Step { .. }
    ));
    let pid = fs::read_to_string(fixture.root.path().join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let process = pontia_runtime::ProcessFingerprint::capture(pid).unwrap();
    (handle.cancel)().await.unwrap();
    assert_eq!(
        process.observe(),
        pontia_runtime::ProcessObservation::Exited
    );
}

#[tokio::test]
async fn failed_login_rejects_invalid_input_and_keeps_native_diagnostics_private() {
    let fixture = Fixture::new(
        r#"
echo 'https://platform.claude.com/oauth/authorize'
read -r code
echo "$code" >&2
echo "$code"
exit 1"#,
    );
    for (code, expected) in [
        ("partial", AuthErrorCode::InvalidInput),
        ("a\nb#state", AuthErrorCode::InvalidInput),
        ("private#state", AuthErrorCode::ProviderRejected),
    ] {
        let (handle, mut events) = fixture.login(CONSOLE).await;
        assert!(matches!(
            next(&mut events).await,
            AuthFlowUpdate::Step { .. }
        ));
        handle
            .input
            .as_ref()
            .unwrap()
            .send(AuthInput::AuthCode { code: code.into() })
            .await
            .unwrap();
        if expected == AuthErrorCode::ProviderRejected {
            assert!(matches!(
                next(&mut events).await,
                AuthFlowUpdate::Step {
                    state: AuthSessionState::Completing,
                    ..
                }
            ));
        }
        let AuthFlowUpdate::Failed {
            code: actual,
            message,
            ..
        } = next(&mut events).await
        else {
            panic!("expected failure")
        };
        assert_eq!(actual, expected);
        assert!(!message.contains(code));
    }
}

#[tokio::test]
async fn missing_authorization_url_and_failed_logout_report_errors() {
    let fixture = Fixture::new("echo 'https://example.org/other'; exit 2");
    let (_handle, mut events) = fixture.login(SUBSCRIPTION).await;
    assert!(matches!(
        next(&mut events).await,
        AuthFlowUpdate::Failed {
            code: AuthErrorCode::ParseFailed,
            ..
        }
    ));
    assert!(
        fixture
            .auth
            .logout("default", None, &fixture.context())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn sdk_only_installation_uses_the_hosts_claude_executable() {
    let mut fixture =
        Fixture::new(r#"[ "$*" = 'auth logout' ] && : > "$CLAUDE_CONFIG_DIR/logged-out" "#);
    let root = fixture.root.path();
    fs::rename(root.join("claude"), root.join("sdk-claude")).unwrap();
    let host = root.join("host.mjs");
    fs::write(&host, "").unwrap();
    fixture.auth.host = Some(host);
    let node = root.join("node");
    fs::write(&node, "#!/bin/sh\n[ \"$3\" = \"$CLAUDE_CONFIG_DIR/host.mjs\" ] && echo \"$CLAUDE_CONFIG_DIR/sdk-claude\"\n").unwrap();
    fs::set_permissions(node, fs::Permissions::from_mode(0o755)).unwrap();
    fixture
        .auth
        .logout("default", None, &fixture.context())
        .await
        .unwrap();
    assert!(root.join("logged-out").is_file());
}
