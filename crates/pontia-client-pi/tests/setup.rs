use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};
use std::{cell::RefCell, collections::HashMap, path::Path};

fn environment(home: &Path) -> HashMap<String, String> {
    let pi = home.join(".pontia/tools/bin/pi");
    std::fs::create_dir_all(pi.parent().unwrap()).unwrap();
    std::fs::copy("/bin/true", &pi).unwrap();
    HashMap::from([("PATH".into(), "/bin".into())])
}

struct Runner {
    code: i32,
    calls: RefCell<Vec<(String, Vec<String>)>>,
}
impl CommandRunner for Runner {
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        _: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        self.run(program, args)
    }

    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        self.calls
            .borrow_mut()
            .push((program.into(), args.to_vec()));
        Ok(CommandOutput {
            code: self.code,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}
struct NoDefinitions;
impl DefinitionStore for NoDefinitions {
    fn read(&self, _path: &Path) -> Result<Option<String>, String> {
        panic!("Pi integration does not read service definitions")
    }
    fn install(&self, _path: &Path, _contents: &str) -> Result<bool, String> {
        panic!("Pi integration does not install service definitions")
    }
}

#[test]
fn preparation_is_read_only_and_installation_uses_the_existing_plugin_package() {
    let root = tempfile::tempdir().unwrap();
    let runner = Runner {
        code: 0,
        calls: RefCell::new(Vec::new()),
    };
    let setup = pontia_client_pi::setup::integration()
        .prepare(&environment(root.path()), root.path(), &runner)
        .unwrap();
    assert!(runner.calls.borrow().is_empty());
    setup.preflight(&runner).unwrap();
    setup.install(&runner, &NoDefinitions).unwrap();
    let pi = root
        .path()
        .join(".pontia/tools/bin/pi")
        .display()
        .to_string();
    assert_eq!(
        runner.calls.into_inner(),
        vec![
            (pi.clone(), vec!["--version".into()]),
            (pi.clone(), vec!["list".into()]),
            (
                pi,
                vec!["install".into(), "npm:@pontia/pi-client-plugin".into()]
            ),
        ]
    );
    assert!(setup.service_environment_paths().is_empty());
}

#[test]
fn preflight_and_installation_propagate_native_command_failure() {
    let root = tempfile::tempdir().unwrap();
    let runner = Runner {
        code: 1,
        calls: RefCell::new(Vec::new()),
    };
    let setup = pontia_client_pi::setup::integration()
        .prepare(&environment(root.path()), root.path(), &runner)
        .unwrap();
    assert!(setup.preflight(&runner).is_err());
    assert!(setup.install(&runner, &NoDefinitions).is_err());
}

#[cfg(unix)]
#[test]
fn version_preflight_ignores_output_encoding_but_respects_exit_status() {
    use pontia_runtime::local_service::ProcessCommandRunner;
    use std::{os::unix::fs::PermissionsExt, path::PathBuf};

    struct VersionWrapper(PathBuf);
    impl CommandRunner for VersionWrapper {
        fn run(&self, _program: &str, args: &[String]) -> Result<CommandOutput, String> {
            ProcessCommandRunner.run(self.0.to_str().unwrap(), args)
        }
        fn run_status(&self, _program: &str, args: &[String]) -> Result<i32, String> {
            ProcessCommandRunner.run_status(self.0.to_str().unwrap(), args)
        }
    }

    let root = tempfile::tempdir().unwrap();
    for (code, succeeds) in [(0, true), (7, false)] {
        let path = root.path().join(format!("pi-wrapper-{code}"));
        std::fs::write(
            &path,
            format!("#!/bin/sh\nprintf '\\377'\nprintf '\\376' >&2\nexit {code}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let runner = VersionWrapper(path);
        let setup = pontia_client_pi::setup::integration()
            .prepare(&environment(root.path()), root.path(), &runner)
            .unwrap();

        assert_eq!(setup.preflight(&runner).is_ok(), succeeds);
    }
}

struct Packages {
    directory: std::path::PathBuf,
    source: String,
    commands: RefCell<Vec<Vec<String>>>,
    command_code: i32,
}

impl CommandRunner for Packages {
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        _: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        self.run(program, args)
    }

    fn run(&self, _: &str, args: &[String]) -> Result<CommandOutput, String> {
        let stdout = if args[0] == "list" {
            format!(
                "User packages:\n  {}\n    {}\n",
                self.source,
                self.directory.display()
            )
        } else {
            if matches!(args[0].as_str(), "install" | "update") {
                self.commands.borrow_mut().push(args.to_vec());
            }
            if args[0] == "install" && self.command_code == 0 {
                std::fs::write(self.directory.join("index.ts"), "export default () => {};")
                    .unwrap();
            }
            String::new()
        };
        Ok(CommandOutput {
            code: if matches!(args[0].as_str(), "install" | "update") {
                self.command_code
            } else {
                0
            },
            stdout,
            stderr: String::new(),
        })
    }
}

#[test]
fn reuses_installed_npm_and_local_plugins_and_repairs_missing_npm_entrypoint() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("package.json"),
        r#"{"name":"@pontia/pi-client-plugin","version":"1.2.3","pi":{"extensions":["index.ts"]}}"#,
    )
    .unwrap();
    std::fs::write(root.path().join("index.ts"), "export default () => {};").unwrap();
    for source in [
        "npm:@pontia/pi-client-plugin".into(),
        root.path().display().to_string(),
    ] {
        let runner = Packages {
            directory: root.path().into(),
            source,
            commands: RefCell::new(Vec::new()),
            command_code: 0,
        };
        let setup = pontia_client_pi::setup::integration()
            .prepare(&environment(root.path()), root.path(), &runner)
            .unwrap();
        setup.install(&runner, &NoDefinitions).unwrap();
        setup.install(&runner, &NoDefinitions).unwrap();
        assert!(runner.commands.borrow().is_empty());
    }
    std::fs::remove_file(root.path().join("index.ts")).unwrap();
    let runner = Packages {
        directory: root.path().into(),
        source: "npm:@pontia/pi-client-plugin".into(),
        commands: RefCell::new(Vec::new()),
        command_code: 0,
    };
    let setup = pontia_client_pi::setup::integration()
        .prepare(&environment(root.path()), root.path(), &runner)
        .unwrap();
    setup.install(&runner, &NoDefinitions).unwrap();
    setup.install(&runner, &NoDefinitions).unwrap();
    assert_eq!(
        *runner.commands.borrow(),
        [["install", "npm:@pontia/pi-client-plugin@1.2.3"]]
    );
    assert!(root.path().join("index.ts").is_file());
}

#[test]
fn maintenance_updates_the_user_package_and_reinstalls_a_damaged_package() {
    for entrypoint_exists in [true, false] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("package.json"),
            r#"{"name":"@pontia/pi-client-plugin","version":"0.1.0","pi":{"extensions":["index.ts"]}}"#,
        )
        .unwrap();
        if entrypoint_exists {
            std::fs::write(root.path().join("index.ts"), "export default () => {};").unwrap();
        }
        let runner = Packages {
            directory: root.path().into(),
            source: "npm:@pontia/pi-client-plugin".into(),
            commands: RefCell::new(Vec::new()),
            command_code: 0,
        };
        pontia_client_pi::setup::integration()
            .maintain(
                &environment(root.path()),
                root.path(),
                &runner,
                &NoDefinitions,
            )
            .unwrap();

        let expected = if entrypoint_exists {
            vec!["update", "npm:@pontia/pi-client-plugin", "--no-approve"]
        } else {
            vec!["install", "npm:@pontia/pi-client-plugin"]
        };
        assert_eq!(*runner.commands.borrow(), [expected]);
        assert!(root.path().join("index.ts").is_file());
    }
}

#[test]
fn maintenance_preserves_local_plugin_installations() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("package.json"),
        r#"{"name":"@pontia/pi-client-plugin","version":"0.0.0","pi":{"extensions":["index.ts"]}}"#,
    )
    .unwrap();
    std::fs::write(root.path().join("index.ts"), "export default () => {};").unwrap();
    let runner = Packages {
        directory: root.path().into(),
        source: root.path().display().to_string(),
        commands: RefCell::new(Vec::new()),
        command_code: 0,
    };
    pontia_client_pi::setup::integration()
        .maintain(
            &environment(root.path()),
            root.path(),
            &runner,
            &NoDefinitions,
        )
        .unwrap();

    assert!(runner.commands.borrow().is_empty());
}

#[test]
fn maintenance_propagates_plugin_installation_failure() {
    let root = tempfile::tempdir().unwrap();
    let runner = Packages {
        directory: root.path().into(),
        source: "npm:@pontia/pi-client-plugin".into(),
        commands: RefCell::new(Vec::new()),
        command_code: 1,
    };
    assert!(
        pontia_client_pi::setup::integration()
            .maintain(
                &environment(root.path()),
                root.path(),
                &runner,
                &NoDefinitions
            )
            .is_err()
    );
    assert_eq!(
        *runner.commands.borrow(),
        [["install", "npm:@pontia/pi-client-plugin"]]
    );
}

#[tokio::test]
async fn detects_only_complete_user_plugins_and_reports_list_failures() {
    use pontia_agent_control::client_contract::{ClientSetup, DetectionContext};
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = tempfile::tempdir().unwrap();
    let pi = root.path().join("pi");
    fs::write(&pi, "#!/bin/sh\n[ \"$1\" = list ] && /bin/cat listing\n").unwrap();
    fs::set_permissions(&pi, fs::Permissions::from_mode(0o755)).unwrap();
    let vars = HashMap::from([("PATH".into(), root.path().display().to_string())]);
    let context = DetectionContext {
        vars: &vars,
        pontia_home: root.path(),
    };
    let integration = pontia_client_pi::setup::integration();
    assert!(integration.detect_setup(&context).await.is_err());
    let package = format!(
        "  npm:@pontia/pi-client-plugin@1.0\n    {}\n",
        root.path().display()
    );
    fs::write(
        root.path().join("package.json"),
        r#"{"name":"@pontia/pi-client-plugin","pi":{"extensions":["index.ts"]}}"#,
    )
    .unwrap();
    fs::write(
        root.path().join("listing"),
        format!("User packages:\n{package}"),
    )
    .unwrap();
    assert!(matches!(
        integration.detect_setup(&context).await.unwrap(),
        ClientSetup::Required(_)
    ));
    fs::write(root.path().join("index.ts"), "").unwrap();
    assert_eq!(
        integration.detect_setup(&context).await.unwrap(),
        ClientSetup::Initialized
    );
    fs::write(
        root.path().join("listing"),
        format!("Project packages:\n{package}"),
    )
    .unwrap();
    assert!(matches!(
        integration.detect_setup(&context).await.unwrap(),
        ClientSetup::Required(_)
    ));
}
