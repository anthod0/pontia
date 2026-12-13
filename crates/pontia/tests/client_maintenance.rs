use pontia::client_maintenance::{MaintenanceClient, maintain_enabled};
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};
use std::{cell::RefCell, collections::HashMap, path::Path};

#[derive(Default)]
struct Platform {
    commands: RefCell<Vec<(String, Vec<String>)>>,
    fail: bool,
    packages: String,
}
impl CommandRunner for Platform {
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        _: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        self.run(program, args)
    }

    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        self.commands
            .borrow_mut()
            .push((program.into(), args.to_vec()));
        Ok(CommandOutput {
            code: if self.fail { 1 } else { 0 },
            stdout: if args == ["list"] {
                self.packages.clone()
            } else {
                String::new()
            },
            stderr: String::new(),
        })
    }
}
impl DefinitionStore for Platform {
    fn read(&self, _: &Path) -> Result<Option<String>, String> {
        panic!("unexpected service access")
    }
    fn install(&self, _: &Path, _: &str) -> Result<bool, String> {
        panic!("unexpected service modification")
    }
}
fn entry(has_record: bool, enabled: bool) -> MaintenanceClient {
    MaintenanceClient {
        client_type: "pi".into(),
        client_key: "default".into(),
        name: "Pi".into(),
        has_record,
        enabled,
    }
}

#[test]
fn maintenance_client_list_accepts_unknown_install_provenance() {
    let entries: Vec<MaintenanceClient> = serde_json::from_value(serde_json::json!([{
        "client_type": "pi",
        "client_key": "default",
        "name": "Pi",
        "has_record": true,
        "enabled": true,
        "install": { "provenance": "future_pkg_manager" }
    }]))
    .unwrap();
    assert_eq!(entries[0].client_type, "pi");
}

fn managed_pi(home: &Path) -> String {
    let pi = home.join(".pontia/tools/bin/pi");
    std::fs::create_dir_all(pi.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("/bin/sh", &pi).unwrap();
    pi.display().to_string()
}

#[test]
fn only_explicitly_enabled_integrations_maintain_artifacts_not_client_binaries() {
    let root = tempfile::tempdir().unwrap();
    let pi = managed_pi(root.path());
    std::fs::write(
        root.path().join("package.json"),
        r#"{"name":"@pontia/pi-client-plugin","version":"0.1.0","pi":{"extensions":["index.ts"]}}"#,
    )
    .unwrap();
    std::fs::write(root.path().join("index.ts"), "export default () => {};").unwrap();
    for (has_record, enabled) in [(false, true), (true, false), (true, true)] {
        let platform = Platform {
            packages: format!(
                "User packages:\n  npm:@pontia/pi-client-plugin\n    {}\n",
                root.path().display()
            ),
            ..Default::default()
        };
        maintain_enabled(
            &[entry(has_record, enabled)],
            &pontia_clients::integrations(),
            &HashMap::new(),
            root.path(),
            &platform,
            &platform,
        )
        .unwrap();
        let calls = platform.commands.into_inner();
        if has_record && enabled {
            assert_eq!(
                calls,
                vec![
                    (pi.clone(), vec!["--version".into()]),
                    (pi.clone(), vec!["list".into()]),
                    (
                        pi.clone(),
                        vec![
                            "update".into(),
                            "npm:@pontia/pi-client-plugin".into(),
                            "--no-approve".into()
                        ]
                    )
                ]
            );
        } else {
            assert!(calls.is_empty());
        }
    }
}

#[test]
fn failed_maintenance_is_not_reported_as_success() {
    let root = tempfile::tempdir().unwrap();
    managed_pi(root.path());
    let platform = Platform {
        fail: true,
        ..Default::default()
    };
    assert!(
        maintain_enabled(
            &[entry(true, true)],
            &pontia_clients::integrations(),
            &HashMap::new(),
            root.path(),
            &platform,
            &platform
        )
        .is_err()
    );
}
