use std::{cell::RefCell, collections::VecDeque, path::Path};

use pontia::{
    lifecycle::{EnabledState, RunState, ServiceManager, ServiceStatus},
    manager::{CommandOutput, CommandRunner, LaunchdManager, SystemdManager},
};

#[derive(Default)]
struct FakeRunner {
    outputs: RefCell<VecDeque<CommandOutput>>,
    calls: RefCell<Vec<(String, Vec<String>)>>,
}

impl FakeRunner {
    fn with_outputs(outputs: Vec<CommandOutput>) -> Self {
        Self {
            outputs: RefCell::new(outputs.into()),
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl CommandRunner for FakeRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        self.calls
            .borrow_mut()
            .push((program.to_string(), args.to_vec()));
        self.outputs
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| "unexpected command".to_string())
    }
}

fn output(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        code,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

#[test]
fn restarting_does_not_enable_or_reinstall_the_service() {
    let runner = FakeRunner::with_outputs(vec![output(0, "", "")]);
    SystemdManager::new(&runner).restart().unwrap();
    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "systemctl".into(),
            vec!["--user".into(), "restart".into(), "pontia.service".into()]
        )]
    );
    let runner = FakeRunner::with_outputs(vec![output(0, "", "")]);
    LaunchdManager::new(&runner, 501).restart().unwrap();
    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "launchctl".into(),
            vec![
                "kickstart".into(),
                "-k".into(),
                "gui/501/dev.pontia.pontiad".into()
            ]
        )]
    );
}

#[test]
fn systemd_reports_normalized_status() {
    let runner = FakeRunner::with_outputs(vec![
        output(0, "enabled\n", ""),
        output(0, "LoadState=loaded\nActiveState=active\n", ""),
    ]);
    let manager = SystemdManager::new(&runner);

    assert_eq!(
        manager.status().expect("status succeeds"),
        ServiceStatus {
            enabled: EnabledState::Enabled,
            loaded: true,
            run_state: RunState::Running,
        }
    );
}

#[test]
fn systemd_failure_diagnostic_includes_the_service_status_output() {
    let runner = FakeRunner::with_outputs(vec![output(
        3,
        "× pontia.service - Pontia Control Plane\n  Error: Address already in use\n",
        "",
    )]);
    let manager = SystemdManager::new(&runner);

    let diagnostic = manager
        .failure_diagnostic()
        .expect("failure diagnostic succeeds");

    assert!(
        diagnostic.contains("Address already in use"),
        "{diagnostic}"
    );
    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "systemctl".to_string(),
            vec!["--user", "status", "pontia.service", "--no-pager", "--full"]
                .into_iter()
                .map(String::from)
                .collect()
        )]
    );
}

#[test]
fn systemd_reloads_and_restarts_changed_running_service() {
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "", ""),
        output(0, "", ""),
    ]);
    let manager = SystemdManager::new(&runner);

    manager
        .apply(
            Path::new("/home/alice/.config/systemd/user/pontia.service"),
            true,
            true,
            ServiceStatus {
                enabled: EnabledState::Enabled,
                loaded: true,
                run_state: RunState::Running,
            },
        )
        .expect("apply succeeds");

    assert_eq!(
        runner.calls.into_inner(),
        vec![
            (
                "systemctl".to_string(),
                vec!["--user", "daemon-reload"]
                    .into_iter()
                    .map(String::from)
                    .collect()
            ),
            (
                "systemctl".to_string(),
                vec!["--user", "restart", "pontia.service"]
                    .into_iter()
                    .map(String::from)
                    .collect()
            ),
        ]
    );
}

#[test]
fn systemd_restarts_running_service_when_lifecycle_requests_it() {
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "", ""),
        output(0, "", ""),
    ]);
    let manager = SystemdManager::new(&runner);

    manager
        .apply(
            Path::new("/home/alice/.config/systemd/user/pontia.service"),
            false,
            true,
            ServiceStatus {
                enabled: EnabledState::Enabled,
                loaded: true,
                run_state: RunState::Running,
            },
        )
        .expect("apply succeeds");

    assert_eq!(
        runner.calls.into_inner().last(),
        Some(&(
            "systemctl".to_string(),
            vec!["--user", "restart", "pontia.service"]
                .into_iter()
                .map(String::from)
                .collect(),
        ))
    );
}

#[test]
fn systemd_down_accepts_already_missing_service() {
    let runner = FakeRunner::with_outputs(vec![output(
        1,
        "",
        "Failed to disable unit: Unit file pontia.service does not exist.",
    )]);
    SystemdManager::new(&runner)
        .down()
        .expect("missing service is already down");
}

#[test]
fn launchd_resolves_the_running_service_executable() {
    let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
    let runner = FakeRunner::with_outputs(vec![output(
        0,
        &format!(
            "gui/501/dev.pontia.pontiad = {{\n program = {}\n pid = 42\n}}\n",
            executable.display()
        ),
        "",
    )]);
    let manager = LaunchdManager::new(&runner, 501);

    assert_eq!(manager.running_executable().unwrap(), executable);
    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "launchctl".to_string(),
            vec!["print", "gui/501/dev.pontia.pontiad"]
                .into_iter()
                .map(String::from)
                .collect(),
        )]
    );
}

#[test]
fn launchd_reports_loaded_failed_service_and_disabled_override() {
    let runner = FakeRunner::with_outputs(vec![
        output(
            0,
            "disabled services = {\n  \"dev.pontia.pontiad\" => true\n}\n",
            "",
        ),
        output(
            0,
            "gui/501/dev.pontia.pontiad = {\n state = exited\n last exit code = 78\n}\n",
            "",
        ),
    ]);
    let manager = LaunchdManager::new(&runner, 501);

    assert_eq!(
        manager.status().expect("status succeeds"),
        ServiceStatus {
            enabled: EnabledState::Disabled,
            loaded: true,
            run_state: RunState::Failed,
        }
    );
}

#[test]
fn launchd_failure_diagnostic_includes_the_service_status_output() {
    let runner = FakeRunner::with_outputs(vec![output(
        0,
        "gui/501/dev.pontia.pontiad = {\n state = exited\n last exit code = 48\n}\n",
        "",
    )]);
    let manager = LaunchdManager::new(&runner, 501);

    let diagnostic = manager
        .failure_diagnostic()
        .expect("failure diagnostic succeeds");

    assert!(diagnostic.contains("last exit code = 48"), "{diagnostic}");
    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "launchctl".to_string(),
            vec!["print", "gui/501/dev.pontia.pontiad"]
                .into_iter()
                .map(String::from)
                .collect()
        )]
    );
}

#[test]
fn launchd_replaces_changed_loaded_definition() {
    let target = "gui/501/dev.pontia.pontiad";
    let path = "/Users/alice/Library/LaunchAgents/dev.pontia.pontiad.plist";
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "state = running", ""),
        output(113, "", "Could not find service"),
        output(5, "", "Bootstrap failed: 37: Operation already in progress"),
        output(0, "", ""),
    ]);
    LaunchdManager::new(&runner, 501)
        .apply(Path::new(path), true, true, running_launch_agent())
        .unwrap();
    let calls = runner.calls.borrow();
    let args: Vec<_> = calls.iter().map(|(_, args)| args.as_slice()).collect();
    assert_eq!(
        args,
        [
            vec!["bootout", target],
            vec!["print", target],
            vec!["print", target],
            vec!["bootstrap", "gui/501", path],
            vec!["bootstrap", "gui/501", path],
        ]
    );
}

fn running_launch_agent() -> ServiceStatus {
    ServiceStatus {
        enabled: EnabledState::Enabled,
        loaded: true,
        run_state: RunState::Running,
    }
}

#[test]
fn launchd_propagates_permanent_reload_errors() {
    for (outputs, diagnostic) in [
        (
            vec![output(0, "", ""), output(1, "", "Permission denied")],
            "Permission denied",
        ),
        (
            vec![
                output(0, "", ""),
                output(113, "", "Could not find service"),
                output(5, "", "Input/output error"),
            ],
            "Input/output error",
        ),
    ] {
        let runner = FakeRunner::with_outputs(outputs);
        let error = LaunchdManager::new(&runner, 501)
            .apply(
                Path::new("/agent.plist"),
                true,
                true,
                running_launch_agent(),
            )
            .unwrap_err();
        assert!(error.contains(diagnostic), "{error}");
    }
}

#[test]
fn launchd_returns_last_bootstrap_error_if_teardown_stays_in_progress() {
    let mut outputs = vec![output(0, "", ""), output(113, "", "Could not find service")];
    outputs.extend((0..100).map(|_| output(5, "", "37: Operation already in progress")));
    let runner = FakeRunner::with_outputs(outputs);
    let error = LaunchdManager::new(&runner, 501)
        .apply(
            Path::new("/agent.plist"),
            true,
            true,
            running_launch_agent(),
        )
        .unwrap_err();
    assert!(
        error.contains("37: Operation already in progress"),
        "{error}"
    );
}

#[test]
fn launchd_times_out_if_bootout_leaves_job_loaded() {
    let runner = FakeRunner::with_outputs((0..100).map(|_| output(0, "", "")).collect());
    let error = LaunchdManager::new(&runner, 501)
        .apply(
            Path::new("/agent.plist"),
            true,
            true,
            running_launch_agent(),
        )
        .unwrap_err();
    assert!(error.contains("timed out"), "{error}");
    assert!(
        runner
            .calls
            .borrow()
            .iter()
            .all(|(_, args)| args[0] != "bootstrap")
    );
}

#[test]
fn launchd_restarts_loaded_service_when_lifecycle_requests_it() {
    let runner = FakeRunner::with_outputs(vec![output(0, "", ""), output(0, "", "")]);
    let manager = LaunchdManager::new(&runner, 501);

    manager
        .apply(
            Path::new("/Users/alice/Library/LaunchAgents/dev.pontia.pontiad.plist"),
            false,
            true,
            ServiceStatus {
                enabled: EnabledState::Enabled,
                loaded: true,
                run_state: RunState::Running,
            },
        )
        .expect("apply succeeds");

    assert_eq!(
        runner.calls.into_inner(),
        vec![(
            "launchctl".to_string(),
            vec!["kickstart", "-k", "gui/501/dev.pontia.pontiad"]
                .into_iter()
                .map(String::from)
                .collect()
        ),]
    );
}

#[test]
fn launchd_down_is_idempotent_when_service_is_not_loaded() {
    let runner = FakeRunner::with_outputs(vec![
        output(0, "disabled services = {\n}\n", ""),
        output(
            113,
            "",
            "Could not find service \"dev.pontia.pontiad\" in domain for user gui: 501",
        ),
        output(0, "", ""),
    ]);
    let manager = LaunchdManager::new(&runner, 501);

    manager.down().expect("already unloaded service is down");

    assert_eq!(
        runner.calls.into_inner().last(),
        Some(&(
            "launchctl".to_string(),
            vec!["disable", "gui/501/dev.pontia.pontiad"]
                .into_iter()
                .map(String::from)
                .collect(),
        ))
    );
}

#[test]
fn systemd_sets_and_preserves_codex_home() {
    let runner = FakeRunner::default();
    let configured = SystemdManager::with_environment_paths(
        &runner,
        vec!["CODEX_HOME"],
        &[("CODEX_HOME".into(), "/srv/codex home".into())],
    );
    let definition = configured
        .render_definition(
            Path::new("/opt/pontiad"),
            Path::new("/srv/pontia"),
            "https://pontia.dev",
            None,
        )
        .expect("render configured CODEX_HOME");
    assert!(definition.contains("Environment=\"CODEX_HOME=/srv/codex home\""));
    assert_eq!(
        configured.persisted_client_paths(&definition).unwrap(),
        vec![("CODEX_HOME".into(), "/srv/codex home".into())]
    );

    let preserved = SystemdManager::with_environment_paths(&runner, vec!["CODEX_HOME"], &[])
        .render_definition(
            Path::new("/opt/pontiad"),
            Path::new("/srv/pontia"),
            "https://pontia.dev",
            Some(&definition),
        )
        .expect("preserve configured CODEX_HOME");
    assert_eq!(preserved, definition);
}

#[test]
fn launchd_sets_and_preserves_client_home_and_search_paths() {
    let runner = FakeRunner::default();
    let configured = LaunchdManager::with_environment_paths(
        &runner,
        501,
        vec!["CODEX_HOME"],
        &[("CODEX_HOME".into(), "/Users/alice/Codex Home".into())],
        vec!["/opt/homebrew/bin".into()],
    );
    let definition = configured
        .render_definition(
            Path::new("/opt/pontiad"),
            Path::new("/Users/alice/.pontia"),
            "https://pontia.dev",
            None,
        )
        .unwrap();

    assert_eq!(
        configured.persisted_client_paths(&definition).unwrap(),
        vec![("CODEX_HOME".into(), "/Users/alice/Codex Home".into())]
    );
    let preserved =
        LaunchdManager::with_environment_paths(&runner, 501, vec!["CODEX_HOME"], &[], Vec::new())
            .render_definition(
                Path::new("/opt/pontiad"),
                Path::new("/Users/alice/.pontia"),
                "https://pontia.dev",
                Some(&definition),
            )
            .unwrap();

    assert!(
        preserved.contains("<key>CODEX_HOME</key>\n    <string>/Users/alice/Codex Home</string>")
    );
    assert_eq!(preserved, definition);
}

#[test]
fn managers_extract_persisted_home_from_their_rendered_definition() {
    let runner = FakeRunner::default();
    let systemd = SystemdManager::new(&runner);
    let unit = systemd
        .render_definition(
            Path::new("/opt/pontiad"),
            Path::new("/home/a/Pontia % home"),
            "https://pontia.dev",
            None,
        )
        .unwrap();
    assert_eq!(
        systemd.persisted_home(&unit).unwrap(),
        Path::new("/home/a/Pontia % home")
    );

    let launchd = LaunchdManager::new(&runner, 501);
    let plist = launchd
        .render_definition(
            Path::new("/opt/pontiad"),
            Path::new("/Users/a/Pontia & home"),
            "https://pontia.dev",
            None,
        )
        .unwrap();
    assert_eq!(
        launchd.persisted_home(&plist).unwrap(),
        Path::new("/Users/a/Pontia & home")
    );
}

#[test]
fn client_setup_replaces_selected_paths_and_retains_other_clients_on_both_platforms() {
    let runner = FakeRunner::default();
    let names = vec!["CODEX_HOME", "PONTIA_CLAUDE_HOST_PATH", "CLAUDE_CONFIG_DIR"];
    let original_paths = vec![
        ("CODEX_HOME".into(), "/srv/codex".into()),
        (
            "PONTIA_CLAUDE_HOST_PATH".into(),
            "/srv/claude/host.js".into(),
        ),
        ("CLAUDE_CONFIG_DIR".into(), "/srv/claude/config".into()),
    ];
    let selected_paths = vec![("CODEX_HOME".into(), "/srv/selected-codex".into())];
    let pairs: Vec<(Box<dyn ServiceManager>, Box<dyn ServiceManager>)> = vec![
        (
            Box::new(SystemdManager::with_environment_paths(
                &runner,
                names.clone(),
                &original_paths,
            )),
            Box::new(SystemdManager::with_environment_paths(
                &runner,
                names.clone(),
                &selected_paths,
            )),
        ),
        (
            Box::new(LaunchdManager::with_environment_paths(
                &runner,
                501,
                names.clone(),
                &original_paths,
                Vec::new(),
            )),
            Box::new(LaunchdManager::with_environment_paths(
                &runner,
                501,
                names,
                &selected_paths,
                Vec::new(),
            )),
        ),
    ];
    for (original, updated) in pairs {
        let before = original
            .render_definition(
                Path::new("/bin/pontiad"),
                Path::new("/srv/pontia"),
                "https://pontia.dev",
                None,
            )
            .unwrap();
        let after = updated
            .render_definition(
                Path::new("/bin/pontiad"),
                Path::new("/srv/pontia"),
                "https://pontia.dev",
                Some(&before),
            )
            .unwrap();
        let paths: std::collections::HashMap<_, _> = updated
            .persisted_client_paths(&after)
            .unwrap()
            .into_iter()
            .collect();
        assert_eq!(paths["CODEX_HOME"], Path::new("/srv/selected-codex"));
        assert_eq!(
            paths["PONTIA_CLAUDE_HOST_PATH"],
            Path::new("/srv/claude/host.js")
        );
        assert_eq!(paths["CLAUDE_CONFIG_DIR"], Path::new("/srv/claude/config"));
    }
}

#[test]
fn applying_unchanged_healthy_services_does_not_run_mutating_commands() {
    let runner = FakeRunner::default();
    let status = ServiceStatus {
        enabled: EnabledState::Enabled,
        loaded: true,
        run_state: RunState::Running,
    };
    SystemdManager::new(&runner)
        .apply(Path::new("/service"), false, false, status)
        .unwrap();
    LaunchdManager::new(&runner, 501)
        .apply(Path::new("/service"), false, false, status)
        .unwrap();
    assert!(runner.calls.borrow().is_empty());
}

#[test]
fn systemd_starts_a_stopped_enabled_service_without_reloading_or_enabling_it() {
    let runner = FakeRunner::with_outputs(vec![output(0, "", "")]);
    SystemdManager::new(&runner)
        .apply(
            Path::new("/service"),
            false,
            false,
            ServiceStatus {
                enabled: EnabledState::Enabled,
                loaded: true,
                run_state: RunState::Stopped,
            },
        )
        .unwrap();
    assert_eq!(
        runner.calls.borrow().as_slice(),
        &[(
            "systemctl".into(),
            vec!["--user".into(), "start".into(), "pontia.service".into()]
        )]
    );
}

#[test]
fn uninstall_removes_service_definition_only_after_stopping_succeeds() {
    let root = tempfile::tempdir().unwrap();
    let runner = FakeRunner::with_outputs(vec![output(1, "", "permission denied")]);
    let manager = SystemdManager::new(&runner);
    let path = manager.definition_path(root.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "service definition").unwrap();
    assert!(manager.uninstall(root.path()).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "service definition"
    );

    let runner = FakeRunner::with_outputs(vec![output(0, "", ""), output(0, "", "")]);
    SystemdManager::new(&runner).uninstall(root.path()).unwrap();
    assert!(!path.exists());
    assert_eq!(
        runner.calls.borrow().last().unwrap().1,
        ["--user", "daemon-reload"]
    );
}

#[test]
fn launchd_uninstall_removes_definition_after_unloading_the_job() {
    let root = tempfile::tempdir().unwrap();
    let runner = FakeRunner::with_outputs(vec![
        output(0, "disabled services = {}", ""),
        output(0, "state = running\n", ""),
        output(0, "", ""),
        output(0, "", ""),
    ]);
    let manager = LaunchdManager::new(&runner, 501);
    let path = manager.definition_path(root.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "service definition").unwrap();
    manager.uninstall(root.path()).unwrap();
    assert!(!path.exists());
    assert!(
        runner
            .calls
            .borrow()
            .iter()
            .any(|(_, args)| args == &["bootout", "gui/501/dev.pontia.pontiad"])
    );
}

#[test]
fn services_save_preserve_and_explicitly_replace_search_paths() {
    use pontia_runtime::local_service::service_executable_search_path;
    use std::ffi::OsStr;

    let runner = FakeRunner::default();
    let search_path = service_executable_search_path(Some(OsStr::new(
        "/custom/pontia/bin::relative:/opt/agent tools%&/bin:/usr/bin:/custom/pontia/bin",
    )))
    .unwrap();
    let replacement =
        service_executable_search_path(Some(OsStr::new("/new/agents:/usr/bin"))).unwrap();
    for (systemd, saved_path, refreshed_path) in [
        (
            true,
            "Environment=\"PATH=/custom/pontia/bin:/opt/agent tools%%&/bin:/usr/bin\"",
            "Environment=\"PATH=/new/agents:/usr/bin\"",
        ),
        (
            false,
            "<key>PATH</key>\n    <string>/custom/pontia/bin:/opt/agent tools%&amp;/bin:/usr/bin</string>",
            "<key>PATH</key>\n    <string>/new/agents:/usr/bin</string>",
        ),
    ] {
        let manager = |paths| -> Box<dyn ServiceManager> {
            if systemd {
                Box::new(SystemdManager::new(&runner).with_executable_search_path(paths))
            } else {
                Box::new(LaunchdManager::new(&runner, 501).with_executable_search_path(paths))
            }
        };
        let configured = manager(search_path.clone());
        let unattended = manager(Vec::new());
        let refreshed = manager(replacement.clone());
        let render = |manager: &dyn ServiceManager, previous: Option<&str>| {
            manager
                .render_definition(
                    Path::new("/opt/pontiad"),
                    Path::new("/custom/pontia"),
                    "https://pontia.dev",
                    previous,
                )
                .unwrap()
        };
        let saved = render(configured.as_ref(), None);
        assert!(saved.contains(saved_path), "{saved}");
        let preserved = render(unattended.as_ref(), Some(&saved));
        assert_eq!(preserved, saved);
        let updated = render(refreshed.as_ref(), Some(&saved));
        assert!(updated.contains(refreshed_path), "{updated}");
        assert_eq!(updated, render(refreshed.as_ref(), None));
    }
}

#[test]
fn systemd_installs_and_removes_the_scheduled_update() {
    let dir = tempfile::tempdir().unwrap();
    let runner = FakeRunner::with_outputs(vec![output(0, "", ""); 4]);
    let manager = SystemdManager::new(&runner);
    manager
        .enable_auto_update(dir.path(), Path::new("/opt/Pontia 100%/pontia"))
        .unwrap();

    let timer = dir.path().join("pontia-update.timer");
    let service = dir.path().join("pontia-update.service");
    let schedule = std::fs::read_to_string(&timer).unwrap();
    let job = std::fs::read_to_string(&service).unwrap();
    assert!(
        schedule
            .lines()
            .any(|line| line == "OnCalendar=*-*-* 00/6:00:00")
    );
    assert!(
        schedule
            .lines()
            .any(|line| line == "RandomizedDelaySec=10m")
    );
    assert!(job.lines().any(|line| line == "Type=oneshot"));
    assert!(
        job.lines()
            .any(|line| line == r#"ExecStart="/opt/Pontia 100%%/pontia" update"#)
    );

    manager.disable_auto_update(dir.path()).unwrap();
    assert!(!timer.exists() && !service.exists());
    assert_eq!(
        runner
            .calls
            .into_inner()
            .into_iter()
            .map(|(program, args)| format!("{program} {}", args.join(" ")))
            .collect::<Vec<_>>(),
        [
            "systemctl --user daemon-reload",
            "systemctl --user enable --now pontia-update.timer",
            "systemctl --user disable --now pontia-update.timer",
            "systemctl --user daemon-reload",
        ]
    );
}

#[test]
fn systemd_status_reports_schedule_absence_and_manager_errors() {
    let runner = FakeRunner::with_outputs(vec![
        output(
            0,
            "ActiveState=active\nUnitFileState=enabled\nLastTriggerUSec=Tue 06:03\nNextElapseUSecRealtime=Tue 12:09",
            "",
        ),
        output(4, "LoadState=not-found", ""),
        output(1, "", "Failed to connect to bus"),
    ]);
    let manager = SystemdManager::new(&runner);
    let status = manager.auto_update_status().unwrap();
    for field in ["enabled", "Tue 06:03", "Tue 12:09"] {
        assert!(status.contains(field));
    }
    assert!(manager.auto_update_status().unwrap().contains("disabled"));
    assert!(manager.auto_update_status().is_err());
}

#[test]
fn launchd_installs_an_interval_job_and_removes_it_after_bootout() {
    let dir = tempfile::tempdir().unwrap();
    let runner = FakeRunner::with_outputs(vec![
        output(113, "", "Could not find service"),
        output(0, "", ""),
        output(0, "", ""),
        output(0, "", ""),
        output(0, "", ""), // Repeat enable for a loaded job.
        output(0, "", ""),
        output(0, "", ""),
    ]);
    let manager = LaunchdManager::new(&runner, 501);
    let cli = Path::new("/opt/Pontia & Tools/pontia");
    manager.enable_auto_update(dir.path(), cli).unwrap();
    let path = dir.path().join("dev.pontia.update.plist");
    let plist = std::fs::read_to_string(&path).unwrap();
    assert!(
        plist.contains("<string>/opt/Pontia &amp; Tools/pontia</string><string>update</string>")
    );
    assert!(plist.contains("<key>StartInterval</key><integer>21600</integer>"));
    manager.enable_auto_update(dir.path(), cli).unwrap();
    manager.disable_auto_update(dir.path()).unwrap();
    assert!(!path.exists());
    let calls = runner.calls.into_inner();
    assert!(calls.iter().all(|(program, _)| program == "launchctl"));
    assert_eq!(calls[1].1, ["enable", "gui/501/dev.pontia.update"]);
    assert_eq!(calls[2].1, ["bootstrap", "gui/501", path.to_str().unwrap()]);
    assert_eq!(calls[6].1, ["bootout", "gui/501/dev.pontia.update"]);
}

#[test]
fn launchd_status_distinguishes_loaded_missing_and_inaccessible_jobs() {
    let runner = FakeRunner::with_outputs(vec![
        output(0, "state = waiting", ""),
        output(0, "", ""),
        output(113, "", "Could not find service"),
        output(1, "", "Permission denied"),
    ]);
    let manager = LaunchdManager::new(&runner, 501);
    let status = manager.auto_update_status().unwrap();
    assert!(status.contains("enabled") && status.contains("unavailable"));
    assert!(manager.auto_update_status().unwrap().contains("disabled"));
    assert!(manager.auto_update_status().is_err());
}

#[test]
fn failed_timer_shutdown_preserves_the_installed_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "", ""),
        output(1, "", "Failed to connect to bus: No such process"),
    ]);
    let manager = SystemdManager::new(&runner);
    manager
        .enable_auto_update(dir.path(), Path::new("/opt/pontia"))
        .unwrap();
    assert!(manager.disable_auto_update(dir.path()).is_err());
    assert!(dir.path().join("pontia-update.timer").exists());
    assert!(dir.path().join("pontia-update.service").exists());
}
