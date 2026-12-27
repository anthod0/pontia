use std::{collections::HashMap, sync::Arc};

use pontia_agent_control::client_contract::auth::AuthState;

use super::*;

#[path = "../../../pontia-client-acp/test-support/executable.rs"]
mod test_executable;

struct Fixture {
    root: tempfile::TempDir,
    auth: PiAuth,
}

impl Fixture {
    fn new(models: &str, auth_command: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("tools/bin/pi");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::copy("/bin/false", root.path().join("pi")).unwrap();
        let script = format!(
            r#"
[ -z "${{PONTIA_SESSION_TOKEN+x}}" ] || exit 1
printf '%s\n' "$*" >> "$OUT/args"
case "$*" in
  *"--mode rpc"*)
    read request
    printf '%s\n' '{{"type":"response","id":"models","success":true,"data":{{"models":{models}}}}}'
    ;;
  *"auth check"*)
    {auth_command}
    ;;
  *)
    exit 64
    ;;
esac
"#
        );
        test_executable::write_script(&program, &script).unwrap();
        Self { root, auth: PiAuth }
    }

    fn context(&self) -> AuthContext {
        AuthContext {
            pontia_home: self.root.path().to_path_buf(),
            vars: Arc::new(HashMap::from([
                ("PONTIA_SESSION_TOKEN".into(), "parent".into()),
                ("OUT".into(), self.root.path().display().to_string()),
                (
                    "PATH".into(),
                    format!("{}:/usr/bin:/bin", self.root.path().display()),
                ),
            ])),
        }
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.path().join("args"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn registration_exposes_status_only_authentication() {
    let registration = crate::registration();
    let auth = registration.auth.unwrap();
    assert!(auth.supports_auth("default"));
    assert!(!auth.supports_auth("other"));
}

#[tokio::test]
async fn no_available_models_is_unauthenticated() {
    let fixture = Fixture::new("[]", "exit 64");
    let result = fixture
        .auth
        .status("default", &fixture.context())
        .await
        .unwrap();
    assert_eq!(result.state, AuthState::Unauthenticated);
    assert!(result.methods.is_empty());
    assert!(!result.supports_logout);
    let args = fixture.args();
    assert_eq!(args.len(), 1);
    assert!(args[0].contains("--offline") && args[0].contains("--mode rpc"));
}

#[tokio::test]
async fn ready_providers_are_authenticated_without_requesting_credentials() {
    let fixture = Fixture::new(
        r#"[{"provider":"zeta"},{"provider":"alpha"},{"provider":"zeta"}]"#,
        r#"
case "$*" in
  *"--provider alpha"*) printf '%s\n' '{"status":"ready","provider":"alpha","authType":"oauth"}';;
  *"--provider zeta"*) printf '%s\n' '{"status":"ready","provider":"zeta","authType":"api_key"}';;
esac
"#,
    );
    let result = fixture
        .auth
        .status("default", &fixture.context())
        .await
        .unwrap();
    assert_eq!(result.state, AuthState::Authenticated);
    let account = result.account.unwrap();
    assert_eq!(account.label.as_deref(), Some("alpha"));
    assert_eq!(account.provider.as_deref(), Some("alpha"));
    assert_eq!(account.plan.as_deref(), Some("oauth"));
    assert_eq!(
        result.detail.as_deref(),
        Some("Ready providers: alpha (oauth), zeta (api_key)")
    );
    let args = fixture.args();
    assert_eq!(args.len(), 3);
    for args in args.iter().filter(|args| args.contains("auth check")) {
        assert!(args.contains("--json") && args.contains("--no-refresh"));
        assert!(!args.contains("--credentials"));
    }
}

#[tokio::test]
async fn providers_without_credentials_are_unauthenticated() {
    let fixture = Fixture::new(
        r#"[{"provider":"openai"}]"#,
        r#"printf '%s\n' '{"status":"not_ready","provider":"openai","reason":"credentials_not_configured"}'; exit 1"#,
    );
    let result = fixture
        .auth
        .status("default", &fixture.context())
        .await
        .unwrap();
    assert_eq!(result.state, AuthState::Unauthenticated);
    assert!(result.account.is_none());
}

#[tokio::test]
async fn available_extension_provider_is_authenticated_when_auth_check_cannot_load_it() {
    let fixture = Fixture::new(
        r#"[{"provider":"kiro"}]"#,
        r#"printf '%s\n' '{"status":"not_ready","provider":"kiro","reason":"provider_not_found"}'; exit 1"#,
    );
    let result = fixture
        .auth
        .status("default", &fixture.context())
        .await
        .unwrap();
    assert_eq!(result.state, AuthState::Authenticated);
    let account = result.account.unwrap();
    assert_eq!(account.provider.as_deref(), Some("kiro"));
    assert!(account.plan.is_none());
}

#[tokio::test]
async fn invalid_or_unparseable_checks_are_unknown() {
    for (auth_command, expected_detail) in [
        (
            r#"printf '%s\n' '{"status":"invalid","provider":"openai","reason":"invalid_state"}'; exit 2"#,
            "Pi authentication check returned invalid state for openai",
        ),
        (
            r#"printf '%s\n' 'not json'; exit 2"#,
            "serialization error:",
        ),
        ("exit 127", "serialization error:"),
    ] {
        let fixture = Fixture::new(r#"[{"provider":"openai"}]"#, auth_command);
        let result = fixture
            .auth
            .status("default", &fixture.context())
            .await
            .unwrap();
        assert_eq!(result.state, AuthState::Unknown);
        assert!(
            result
                .detail
                .as_deref()
                .unwrap()
                .starts_with(expected_detail),
            "{:?}",
            result.detail
        );
    }
}

#[tokio::test]
async fn status_probe_times_out() {
    let fixture = Fixture::new(r#"[{"provider":"openai"}]"#, "exec sleep 2");
    let result = fixture
        .auth
        .status_with_timeout("default", &fixture.context(), Duration::from_millis(200))
        .await
        .unwrap();
    assert_eq!(result.state, AuthState::Unknown);
    assert_eq!(
        result.detail.as_deref(),
        Some("Pi authentication status check timed out")
    );
}
