use std::{cell::RefCell, collections::HashMap, fs, io::Cursor, net::SocketAddr, path::Path};

use pontia::init::{InitPlatform, run};
use pontia_agent_control::client_contract::{ClientIntegration, PreparedClientIntegration};
use pontia_config::AppConfig;
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};
use std::{path::PathBuf, sync::Arc};

struct FakeIntegration {
    name: &'static str,
    detected: bool,
}
struct FakeSetup {
    name: &'static str,
    home: PathBuf,
}
impl ClientIntegration for FakeIntegration {
    fn prepare_uninstall(
        &self,
        _: &HashMap<String, String>,
        _: &Path,
        _: &dyn CommandRunner,
    ) -> Result<
        Option<Box<dyn pontia_agent_control::client_contract::PreparedClientUninstall>>,
        String,
    > {
        unreachable!("initialization does not uninstall integrations")
    }
    fn client_type(&self) -> &'static str {
        self.name
    }
    fn detect(
        &self,
        _: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        use pontia_agent_control::client_contract::ClientDetection;
        if self.detected {
            ClientDetection::detected(self.name)
        } else {
            ClientDetection::not_detected()
        }
    }
    fn skipped_summary(&self) -> Vec<String> {
        Vec::new()
    }
    fn prepare(
        &self,
        vars: &HashMap<String, String>,
        home: &Path,
        runner: &dyn CommandRunner,
    ) -> Result<Box<dyn PreparedClientIntegration>, String> {
        if self.name == "codex" {
            runner.run("inspect-codex", &[])?;
        }
        Ok(Box::new(FakeSetup {
            name: self.name,
            home: vars
                .get("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex")),
        }))
    }
}
impl PreparedClientIntegration for FakeSetup {
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
    fn preflight(&self, _runner: &dyn CommandRunner) -> Result<(), String> {
        Ok(())
    }
    fn install(
        &self,
        runner: &dyn CommandRunner,
        _definitions: &dyn DefinitionStore,
    ) -> Result<(), String> {
        let event = match self.name {
            "pi" => "install-pi".to_string(),
            _ => format!("initialize-codex:{}", self.home.display()),
        };
        runner.run(&event, &[]).map(|_| ())
    }
    fn completion(&self) -> &'static str {
        "Installed integration"
    }
    fn service_environment_paths(&self) -> Vec<(String, PathBuf)> {
        if self.name == "codex" {
            vec![("CODEX_HOME".into(), self.home.clone())]
        } else {
            Vec::new()
        }
    }
}

impl CommandRunner for FakePlatform {
    fn run(&self, program: &str, _args: &[String]) -> Result<CommandOutput, String> {
        self.events.borrow_mut().push(program.into());
        if program == "install-pi"
            && let Some(error) = self.install_error
        {
            return Err(error.into());
        }
        Ok(CommandOutput {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}
impl DefinitionStore for FakePlatform {
    fn read(&self, _path: &Path) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn install(&self, _path: &Path, _contents: &str) -> Result<bool, String> {
        Ok(true)
    }
}

struct FakePlatform {
    events: RefCell<Vec<String>>,
    install_error: Option<&'static str>,
    dashboard_ready: bool,
    service_running: bool,
    enable_error: bool,
    settings_error: bool,
    detected: Vec<&'static str>,
    enabled: RefCell<Vec<(String, String)>>,
    persisted_paths: Vec<(String, PathBuf)>,
}

impl Default for FakePlatform {
    fn default() -> Self {
        Self {
            events: RefCell::new(Vec::new()),
            install_error: None,
            dashboard_ready: true,
            service_running: true,
            enable_error: false,
            settings_error: false,
            detected: vec!["pi"],
            enabled: RefCell::new(Vec::new()),
            persisted_paths: Vec::new(),
        }
    }
}

impl pontia::setup::SetupPlatform for FakePlatform {
    fn integrations(&self) -> Vec<Arc<dyn ClientIntegration>> {
        vec![
            Arc::new(FakeIntegration {
                name: "pi",
                detected: self.detected.contains(&"pi"),
            }),
            Arc::new(FakeIntegration {
                name: "codex",
                detected: self.detected.contains(&"codex"),
            }),
        ]
    }
    fn command_runner(&self) -> &dyn CommandRunner {
        self
    }
    fn definition_store(&self) -> &dyn DefinitionStore {
        self
    }
    fn preflight(&self) -> Result<(), String> {
        self.events.borrow_mut().push("preflight".into());
        Ok(())
    }

    fn fill_random(&self, bytes: &mut [u8]) -> Result<(), String> {
        bytes.fill(7);
        Ok(())
    }

    fn start_service(
        &self,
        config: &AppConfig,
        config_changed: bool,
        environment_paths: &[(String, PathBuf)],
    ) -> Result<(), String> {
        self.events.borrow_mut().push(format!(
            "start:{}:{config_changed}:{}",
            config.pontia_home.display(),
            environment_paths
                .first()
                .map(|(_, home)| home.display().to_string())
                .unwrap_or_else(|| "-".to_string())
        ));
        Ok(())
    }

    fn persisted_environment_paths(&self, _: &Path) -> Result<Vec<(String, PathBuf)>, String> {
        Ok(self.persisted_paths.clone())
    }

    fn service_running(&self, _: &AppConfig) -> Result<bool, String> {
        Ok(self.service_running)
    }

    fn enable_client(&self, _config: &AppConfig, client: &str, key: &str) -> Result<(), String> {
        if self.enable_error {
            return Err("service rejected write".into());
        }
        self.enabled.borrow_mut().push((client.into(), key.into()));
        Ok(())
    }
}

impl InitPlatform for FakePlatform {
    fn enabled_clients(
        &self,
        _: &AppConfig,
    ) -> Result<std::collections::HashSet<(String, String)>, String> {
        if self.settings_error {
            return Err("client settings unavailable".into());
        }
        Ok(self.enabled.borrow().iter().cloned().collect())
    }

    fn dashboard_available(&self, addr: SocketAddr) -> Result<bool, String> {
        self.events
            .borrow_mut()
            .push(format!("dashboard-ready:{addr}"));
        Ok(self.dashboard_ready)
    }
}

fn vars(home: &Path, pontia_home: &Path) -> HashMap<String, String> {
    HashMap::from([
        ("HOME".to_string(), home.display().to_string()),
        ("PONTIA_HOME".to_string(), pontia_home.display().to_string()),
    ])
}

#[test]
fn default_initialization_installs_pi_writes_config_starts_service_and_returns_dashboard() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    let outcome = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("initialize Pontia")
    .expect("initialization completed");

    let config_text = fs::read_to_string(pontia_home.join("config.toml")).expect("read config");
    let config: toml::Value = toml::from_str(&config_text).expect("valid TOML");
    let token = config["external_api_token"].as_str().expect("token");
    assert_eq!(token.len(), 43);
    assert_eq!(config.as_table().unwrap().len(), 1);
    let loaded = pontia_config::AppConfig::from_vars(&vars(&user_home, &pontia_home)).unwrap();
    assert_eq!(loaded.bind_addr.to_string(), "127.0.0.1:8080");
    assert_eq!(loaded.workspace_browser.roots[0].root_id, "home");
    assert_eq!(
        loaded.workspace_browser.roots[0].path,
        user_home.to_str().unwrap()
    );
    assert_eq!(
        platform.events.borrow().as_slice(),
        [
            "preflight",
            "install-pi",
            &format!("start:{}:true:-", pontia_home.display()),
            "dashboard-ready:127.0.0.1:8080",
        ]
    );
    let expected_url = format!("http://127.0.0.1:8080/dashboard?token={token}");
    assert_eq!(outcome.local_dashboard_url, expected_url);
    assert_eq!(
        *platform.enabled.borrow(),
        vec![("pi".into(), "default".into())]
    );
}

#[test]
fn up_and_init_share_credentials_without_materializing_default_roots() {
    for up_first in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let environment = vars(root.path(), &root.path().join("pontia"));
        let platform = FakePlatform::default();
        let prepare = || {
            pontia::local_config::prepare(&environment, |bytes| {
                bytes.fill(9);
                Ok(())
            })
            .unwrap()
        };
        let before = up_first.then(prepare);
        let outcome = run(
            &mut Cursor::new(b"none\n\n"),
            &mut Vec::new(),
            &environment,
            &platform,
        )
        .unwrap()
        .unwrap();
        let after = prepare();
        if let Some(before) = before {
            assert_eq!(before.external_api_token, after.external_api_token);
        }
        let url = url::Url::parse(&outcome.local_dashboard_url).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(8080));
        assert_eq!(url.path(), "/dashboard");
        assert_eq!(
            url.query_pairs().next().unwrap().1,
            after.external_api_token.unwrap()
        );
        let text = fs::read_to_string(after.pontia_home.join("config.toml")).unwrap();
        let persisted: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(persisted.as_table().unwrap().len(), 1);
        assert_eq!(
            after.workspace_browser.roots[0].path,
            root.path().to_str().unwrap()
        );
    }
}

#[test]
fn codex_can_be_initialized_without_pi() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"codex\n\n".to_vec());
    let mut output = Vec::new();

    run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("initialize Codex")
    .expect("initialization completed");

    assert_eq!(
        *platform.enabled.borrow(),
        vec![("codex".into(), "default".into())]
    );
    let events = platform.events.borrow();
    assert!(events.iter().any(|event| event == "inspect-codex"));
    assert!(
        events
            .iter()
            .any(|event| event
                == &format!("initialize-codex:{}", user_home.join(".codex").display()))
    );
    assert!(events.iter().any(|event| event
        == &format!(
            "start:{}:true:{}",
            pontia_home.display(),
            user_home.join(".codex").display()
        )));
}

#[test]
fn codex_can_be_combined_with_pi_during_initialization() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"pi,codex\n\n".to_vec());
    let mut output = Vec::new();

    run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("initialize Pi and Codex")
    .expect("initialization completed");

    let events = platform.events.borrow();
    assert!(events.iter().any(|event| event == "install-pi"));
    assert!(
        events
            .iter()
            .any(|event| event.starts_with("initialize-codex:"))
    );
}

#[test]
fn rerunning_preserves_the_token_comments_and_unknown_config_without_requesting_restart() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    fs::create_dir(&pontia_home).expect("create pontia home");
    fs::write(
        pontia_home.join("config.toml"),
        format!(
            "# keep this comment\nbind_addr = \"127.0.0.1:9090\"\nexternal_api_token = \"existing-token\"\ncustom_setting = \"keep\"\n\n[workspace_browser]\nroots = [\n  # keep this root comment\n  {{ root_id = \"home\", label = \"Home\", path = {:?} }},\n]\n",
            user_home.display().to_string()
        ),
    )
    .expect("write existing config");
    let platform = FakePlatform::default();

    for _ in 0..2 {
        let mut input = Cursor::new(b"\n\n".to_vec());
        let mut output = Vec::new();
        run(
            &mut input,
            &mut output,
            &vars(&user_home, &pontia_home),
            &platform,
        )
        .expect("rerun initialization");
        assert!(
            platform
                .events
                .borrow()
                .contains(&format!("start:{}:false:-", pontia_home.display()))
        );
        platform.events.borrow_mut().clear();
    }

    let config = fs::read_to_string(pontia_home.join("config.toml")).expect("read config");
    assert!(config.contains("# keep this comment"));
    assert!(config.contains("# keep this root comment"));
    assert!(config.contains("custom_setting = \"keep\""));
    assert!(config.contains("external_api_token = \"existing-token\""));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(pontia_home.join("config.toml"))
            .expect("config metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            fs::metadata(&pontia_home).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn rerunning_preserves_an_empty_workspace_root_configuration() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    fs::create_dir(&pontia_home).expect("create pontia home");
    fs::write(
        pontia_home.join("config.toml"),
        "[workspace_browser]\nroots = []\n",
    )
    .expect("write existing config");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("rerun initialization")
    .expect("initialization completed");

    let config_text = fs::read_to_string(pontia_home.join("config.toml")).expect("read config");
    let config: toml::Value = toml::from_str(&config_text).expect("valid TOML");
    assert_eq!(
        config["workspace_browser"]["roots"]
            .as_array()
            .expect("workspace roots")
            .len(),
        0
    );
}

#[test]
fn existing_token_is_query_encoded_in_the_dashboard_url() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    fs::create_dir(&pontia_home).expect("create pontia home");
    fs::write(
        pontia_home.join("config.toml"),
        "external_api_token = \"token with spaces&separator\"\n",
    )
    .expect("write config");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    let outcome = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("initialize Pontia")
    .expect("initialization completed");

    assert!(
        outcome
            .local_dashboard_url
            .ends_with("?token=token+with+spaces%26separator")
    );
}

#[test]
fn command_scoped_token_is_warned_about_and_never_used_as_daemon_credential() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut environment = vars(&user_home, &pontia_home);
    environment.insert(
        "PONTIA_EXTERNAL_API_TOKEN".to_string(),
        "command-only-secret".to_string(),
    );
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    let outcome = run(&mut input, &mut output, &environment, &platform)
        .expect("initialize Pontia")
        .expect("initialization completed");

    let config = fs::read_to_string(pontia_home.join("config.toml")).expect("read config");
    assert!(!config.contains("command-only-secret"));
    assert!(!outcome.local_dashboard_url.contains("command-only-secret"));
    let output = String::from_utf8(output).expect("UTF-8 output");
    assert!(output.contains("PONTIA_EXTERNAL_API_TOKEN"));
    assert!(!output.contains("command-only-secret"));
}

#[test]
fn invalid_existing_config_errors_do_not_echo_a_token() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    fs::create_dir(&pontia_home).expect("create pontia home");
    fs::write(
        pontia_home.join("config.toml"),
        "external_api_token = \"must-not-leak\"\ninvalid = [\n",
    )
    .expect("write invalid config");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut output = Vec::new();

    let error = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect_err("invalid config must fail");

    assert!(error.contains("failed to load Pontia configuration"));
    assert!(!error.contains("must-not-leak"));
}

#[test]
fn ephemeral_bind_port_is_rejected_before_any_side_effect() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    fs::create_dir(&pontia_home).expect("create pontia home");
    fs::write(
        pontia_home.join("config.toml"),
        "bind_addr = \"127.0.0.1:0\"\n",
    )
    .expect("write config");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(Vec::<u8>::new());
    let mut output = Vec::new();

    let error = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect_err("port zero must be rejected");

    assert!(error.contains("bind_addr"));
    assert!(error.contains("port 0"));
    assert!(platform.events.borrow().is_empty());
}

#[test]
fn cancellation_before_confirmation_has_no_side_effects() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"\nn\n".to_vec());
    let mut output = Vec::new();

    run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("cancel cleanly");

    assert!(platform.events.borrow().is_empty());
    assert!(!pontia_home.join("config.toml").exists());
}

#[test]
fn failed_pi_install_does_not_write_config_or_start_service() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform {
        install_error: Some("pi install failed"),
        ..FakePlatform::default()
    };
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    let error = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect_err("installation must fail");

    assert_eq!(error, "pi install failed");
    assert!(platform.enabled.borrow().is_empty());
    assert_eq!(
        platform.events.borrow().as_slice(),
        ["preflight", "install-pi"]
    );
    assert!(!pontia_home.join("config.toml").exists());
}

#[test]
fn partial_install_failure_enables_only_successfully_initialized_items() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform {
        install_error: Some("failed"),
        ..Default::default()
    };
    assert!(
        run(
            &mut Cursor::new(b"pi,codex\n\n"),
            &mut Vec::new(),
            &vars(root.path(), &root.path().join("pontia")),
            &platform
        )
        .is_err()
    );
    assert_eq!(
        *platform.enabled.borrow(),
        vec![("codex".into(), "default".into())]
    );
}

#[test]
fn failed_enable_write_fails_initialization() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform {
        enable_error: true,
        ..Default::default()
    };
    assert!(
        run(
            &mut Cursor::new(b"\n\n"),
            &mut Vec::new(),
            &vars(root.path(), &root.path().join("pontia")),
            &platform
        )
        .is_err()
    );
    assert!(platform.enabled.borrow().is_empty());
}

#[test]
fn unavailable_dashboard_keeps_started_service_without_returning_a_token_url() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform {
        dashboard_ready: false,
        ..FakePlatform::default()
    };
    let mut input = Cursor::new(b"\n\n".to_vec());
    let mut output = Vec::new();

    let error = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect_err("Dashboard must be available");

    assert!(error.contains("Dashboard is not available"));
    assert!(
        platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("start:"))
    );
    assert!(
        !String::from_utf8(output)
            .expect("UTF-8 output")
            .contains("Dashboard: http")
    );
}

#[test]
fn initialization_only_consumes_agent_selection_and_confirmation_input() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user_home = dir.path().join("home");
    let pontia_home = dir.path().join("pontia");
    fs::create_dir(&user_home).expect("create home");
    let platform = FakePlatform::default();
    let mut input = Cursor::new(b"\n\nnot consumed\n".to_vec());
    let mut output = Vec::new();

    let outcome = run(
        &mut input,
        &mut output,
        &vars(&user_home, &pontia_home),
        &platform,
    )
    .expect("initialize Pontia")
    .expect("initialization completed");

    assert!(
        outcome
            .local_dashboard_url
            .starts_with("http://127.0.0.1:8080/dashboard?token=")
    );
    assert_eq!(input.position(), 2);
}

#[test]
fn selected_integration_requires_only_final_confirmation() {
    for (answers, installed) in [("codex\ny\n", true), ("codex\nn\n", false)] {
        let root = tempfile::tempdir().unwrap();
        let platform = FakePlatform::default();
        let outcome = run(
            &mut Cursor::new(answers),
            &mut Vec::new(),
            &vars(root.path(), &root.path().join("pontia")),
            &platform,
        )
        .unwrap();
        assert_eq!(outcome.is_some(), installed);
        assert_eq!(!platform.enabled.borrow().is_empty(), installed);
    }
}

#[test]
fn setup_applies_and_enables_only_selected_clients_without_consuming_extra_input() {
    for client in [Some("codex"), None] {
        let root = tempfile::tempdir().unwrap();
        let platform = FakePlatform::default();
        let mut input = Cursor::new("codex\nunused\n");
        pontia::setup::run(
            client,
            &mut input,
            &mut Vec::new(),
            &vars(root.path(), &root.path().join("pontia")),
            &platform,
        )
        .unwrap();
        assert_eq!(input.position(), if client.is_some() { 0 } else { 6 });
        assert_eq!(
            *platform.enabled.borrow(),
            vec![("codex".to_string(), "default".to_string())]
        );
        let events = platform.events.borrow();
        assert!(!events.iter().any(|event| event == "install-pi"));
        assert!(
            events
                .iter()
                .any(|event| event.starts_with("initialize-codex:"))
        );
        assert!(
            !events
                .iter()
                .any(|event| event == "preflight" || event.starts_with("start:"))
        );
    }
}

#[test]
fn setup_detects_acp_commands_and_enables_the_registered_key() {
    for (key, command) in [
        ("kiro", "kiro-cli"),
        ("grok", "grok"),
        ("antigravity", "agy"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("pontia");
        let bin = home.join("tools/bin");
        fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink("/bin/true", bin.join(command)).unwrap();
        let vars = vars(root.path(), &home);
        let platform = FakePlatform::default();
        let mut output = Vec::new();
        pontia::setup::run(
            Some(key),
            &mut Cursor::new(""),
            &mut output,
            &vars,
            &platform,
        )
        .unwrap();
        assert!(platform.events.borrow().is_empty());
        assert!(
            pontia::local_config::load(&vars)
                .unwrap()
                .external_api_token
                .is_some()
        );
        assert_eq!(
            *platform.enabled.borrow(),
            vec![("acp".to_string(), key.to_string())]
        );
        assert!(
            String::from_utf8(output)
                .unwrap()
                .contains(&format!("Enabled {key}"))
        );
    }
}

#[test]
fn setup_defaults_include_detected_acp_and_native_clients() {
    let root = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink("/bin/true", root.path().join("grok")).unwrap();
    let mut vars = vars(root.path(), &root.path().join("pontia"));
    vars.insert("PATH".into(), root.path().display().to_string());
    let platform = FakePlatform::default();
    let mut output = Vec::new();
    pontia::setup::run(None, &mut Cursor::new("\n"), &mut output, &vars, &platform).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("[x] grok"));
    assert!(output.contains("[ ] kiro"));
    assert_eq!(
        *platform.enabled.borrow(),
        vec![
            ("pi".to_string(), "default".to_string()),
            ("acp".to_string(), "grok".to_string())
        ]
    );
}

#[test]
fn missing_acp_command_stops_setup_before_any_changes() {
    for client in [Some("kiro"), None] {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("pontia");
        let platform = FakePlatform::default();
        let error = pontia::setup::run(
            client,
            &mut Cursor::new("pi,kiro\n"),
            &mut Vec::new(),
            &vars(root.path(), &home),
            &platform,
        )
        .unwrap_err();
        assert!(error.contains("kiro-cli: executable not found"), "{error}");
        assert!(platform.events.borrow().is_empty());
        assert!(platform.enabled.borrow().is_empty());
        assert!(!home.exists());
    }
}

#[tokio::test]
async fn offline_setup_saves_native_and_acp_clients_without_service_management() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("pontia");
    let mut vars = vars(root.path(), &home);
    std::os::unix::fs::symlink("/bin/true", root.path().join("grok")).unwrap();
    vars.insert("PATH".into(), root.path().display().to_string());
    let platform = FakePlatform {
        service_running: false,
        ..Default::default()
    };
    let mut output = Vec::new();
    pontia::setup::run(
        None,
        &mut Cursor::new("pi,grok\n"),
        &mut output,
        &vars,
        &platform,
    )
    .unwrap();
    assert!(String::from_utf8(output).unwrap().contains("pontia up"));
    assert!(platform.enabled.borrow().is_empty());
    assert!(
        !platform
            .events
            .borrow()
            .iter()
            .any(|event| event == "preflight" || event.starts_with("start:"))
    );
    let config = pontia::local_config::load(&vars).unwrap();
    assert!(config.external_api_token.is_some());
    let db = pontia_storage_sqlite::connect_sqlite(&config.database_url)
        .await
        .unwrap();
    let clients =
        pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(db);
    for (client, key) in [("pi", "default"), ("acp", "grok")] {
        assert!(clients.get(client, key).await.unwrap().unwrap().enabled);
    }
}

#[test]
fn setup_propagates_online_enablement_failure() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform {
        enable_error: true,
        ..Default::default()
    };
    let error = pontia::setup::run(
        Some("pi"),
        &mut Cursor::new(""),
        &mut Vec::new(),
        &vars(root.path(), &root.path().join("pontia")),
        &platform,
    )
    .unwrap_err();
    assert!(error.contains("service rejected write"));
    assert!(error.contains("pontia up"));
    assert!(platform.enabled.borrow().is_empty());
}

#[test]
fn failed_setup_does_not_configure_service_or_enable_clients() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform {
        install_error: Some("failed"),
        ..Default::default()
    };
    let pontia_home = root.path().join("pontia");
    assert!(
        pontia::setup::run(
            Some("pi"),
            &mut Cursor::new(""),
            &mut Vec::new(),
            &vars(root.path(), &pontia_home),
            &platform
        )
        .is_err()
    );
    assert!(platform.enabled.borrow().is_empty());
    assert!(
        !platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("start:"))
    );
    assert!(!pontia_home.exists());
}

#[test]
fn unsupported_setup_client_has_no_side_effects() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform::default();
    assert!(
        pontia::setup::run(
            Some("acp"),
            &mut Cursor::new(""),
            &mut Vec::new(),
            &vars(root.path(), &root.path().join("pontia")),
            &platform
        )
        .is_err()
    );
    assert!(platform.events.borrow().is_empty());
}

#[test]
fn setup_reuses_persisted_paths() {
    let root = tempfile::tempdir().unwrap();
    let saved_home = root.path().join("saved-codex");
    let platform = FakePlatform {
        persisted_paths: vec![("CODEX_HOME".into(), saved_home.clone())],
        ..Default::default()
    };
    let mut vars = vars(root.path(), &root.path().join("pontia"));
    for expected in [saved_home, root.path().join("chosen-codex")] {
        pontia::setup::run(
            Some("codex"),
            &mut Cursor::new(""),
            &mut Vec::new(),
            &vars,
            &platform,
        )
        .unwrap();
        assert!(
            platform
                .events
                .borrow()
                .contains(&format!("initialize-codex:{}", expected.display()))
        );
        vars.insert(
            "CODEX_HOME".into(),
            root.path().join("chosen-codex").display().to_string(),
        );
    }
}

#[test]
fn initialization_selects_detected_clients_and_rechecks_on_rerun() {
    let root = tempfile::tempdir().unwrap();
    let vars = vars(root.path(), &root.path().join("pontia"));
    let mut platform = FakePlatform {
        detected: vec!["codex"],
        ..Default::default()
    };
    run(&mut Cursor::new("\ny\n"), &mut Vec::new(), &vars, &platform).unwrap();
    assert_eq!(
        *platform.enabled.borrow(),
        vec![("codex".into(), "default".into())]
    );
    platform.detected = vec!["pi"];
    platform.events.borrow_mut().clear();
    run(&mut Cursor::new("\ny\n"), &mut Vec::new(), &vars, &platform).unwrap();
    assert!(
        platform
            .events
            .borrow()
            .iter()
            .any(|event| event == "install-pi")
    );
    assert!(
        !platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("initialize-codex:"))
    );
    assert_eq!(
        *platform.enabled.borrow(),
        vec![
            ("codex".into(), "default".into()),
            ("pi".into(), "default".into())
        ]
    );
}

#[test]
fn no_detected_clients_still_allows_setup_and_manual_selection() {
    let root = tempfile::tempdir().unwrap();
    let vars = vars(root.path(), &root.path().join("pontia"));
    let platform = FakePlatform {
        detected: vec![],
        ..Default::default()
    };
    for _ in 0..2 {
        run(&mut Cursor::new("\ny\n"), &mut Vec::new(), &vars, &platform).unwrap();
        assert!(platform.enabled.borrow().is_empty());
    }
    run(
        &mut Cursor::new("pi\ny\n"),
        &mut Vec::new(),
        &vars,
        &platform,
    )
    .unwrap();
    assert_eq!(
        *platform.enabled.borrow(),
        vec![("pi".into(), "default".into())]
    );
}

#[test]
fn missing_token_in_an_existing_installation_uses_detection_without_disabling_saved_clients() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("pontia");
    fs::create_dir_all(home.join("data")).unwrap();
    let platform = FakePlatform {
        detected: vec![],
        ..Default::default()
    };
    platform
        .enabled
        .borrow_mut()
        .push(("codex".into(), "default".into()));
    run(
        &mut Cursor::new("\ny\n"),
        &mut Vec::new(),
        &vars(root.path(), &home),
        &platform,
    )
    .unwrap();
    assert!(home.join("config.toml").is_file());
    assert!(
        !platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("initialize-codex:") || event == "install-pi")
    );
    assert_eq!(
        *platform.enabled.borrow(),
        vec![("codex".into(), "default".into())]
    );
}

#[test]
fn failed_settings_read_does_not_fall_back_to_recommended_clients() {
    let root = tempfile::tempdir().unwrap();
    let vars = vars(root.path(), &root.path().join("pontia"));
    let mut platform = FakePlatform::default();
    run(
        &mut Cursor::new("none\ny\n"),
        &mut Vec::new(),
        &vars,
        &platform,
    )
    .unwrap();
    platform.events.borrow_mut().clear();
    platform.settings_error = true;
    assert!(run(&mut Cursor::new("\ny\n"), &mut Vec::new(), &vars, &platform).is_err());
    assert!(platform.enabled.borrow().is_empty());
    assert!(
        !platform
            .events
            .borrow()
            .iter()
            .any(|event| event == "install-pi")
    );
}

#[test]
fn post_install_setup_configures_integration_without_enabling_it() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform::default();
    pontia::setup::installed(
        "codex",
        false,
        &mut Vec::new(),
        &vars(root.path(), &root.path().join("pontia")),
        &platform,
    )
    .unwrap();
    assert!(platform.enabled.borrow().is_empty());
    assert!(
        platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("start:"))
    );
    assert!(
        platform
            .events
            .borrow()
            .iter()
            .any(|event| event.starts_with("initialize-codex:"))
    );
}

#[test]
fn post_upgrade_setup_configures_only_the_client_integration() {
    let root = tempfile::tempdir().unwrap();
    let platform = FakePlatform::default();
    let pontia_home = root.path().join("pontia");
    pontia::setup::installed(
        "pi",
        true,
        &mut Vec::new(),
        &vars(root.path(), &pontia_home),
        &platform,
    )
    .unwrap();
    assert_eq!(*platform.events.borrow(), ["install-pi"]);
    assert!(platform.enabled.borrow().is_empty());
    assert!(!pontia_home.join("config.toml").exists());
}
