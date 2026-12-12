//! Runtime control boundary.
//!
//! The MVP generic runtime records a binding and immediately reports ready. This
//! module stays independent from HTTP transport details.

pub mod auth_process;
pub mod client_operations;
pub mod client_setup;
mod detached;
pub mod executable;
mod in_process;
pub mod launch_lock;
pub mod local_service;
mod manager;
mod paths;
pub mod process;
mod script;
pub mod self_update;
mod session_identifier;
mod tmux;
mod types;

pub use detached::diagnostics::{DiagnosedChild, ProcessExit, process_exit};
pub use detached::{detached_command, reap_detached_child};
pub use manager::GenericRuntimeManager;
pub use process::{ProcessFingerprint, ProcessObservation};
use std::path::PathBuf;
pub use tmux::{is_alive, kill_owned_pane, pane_binding, pane_processes, spawn_tmux_session};
pub use types::{AgentInput, RuntimeStartRequest, RuntimeStartResult, TmuxLaunchOptions};

/// Login-shell defaults captured once at daemon startup.
pub static SHELL_ENVIRONMENT: std::sync::OnceLock<std::collections::BTreeMap<String, String>> =
    std::sync::OnceLock::new();

pub const SESSION_TOKEN_ENV: &str = "PONTIA_SESSION_TOKEN";

pub const SESSION_ENVIRONMENT_VARIABLES: [&str; 12] = [
    "PONTIA_SESSION_ID",
    "PONTIA_CLIENT_TYPE",
    "PONTIA_RUNTIME_INSTANCE_ID",
    "PONTIA_WORKSPACE",
    "PONTIA_RUNTIME_LOG",
    "PONTIA_BOT_ID",
    "PONTIA_BOT_TOPIC_ID",
    SESSION_TOKEN_ENV,
    "PONTIA_BOT_API_ADDR",
    "PONTIA_WORKFLOW_ID",
    "PONTIA_WORKFLOW_PATCH_ID",
    "PONTIA_EXTERNAL_API_TOKEN",
];

/// Start with the parent environment minus credentials and identity of its session.
pub fn child_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    clear_session_environment(&mut command);
    command
}

/// Strip session data from commands built with an explicit copy of the parent environment.
pub fn clear_session_environment(command: &mut std::process::Command) {
    for name in SESSION_ENVIRONMENT_VARIABLES {
        command.env_remove(name);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PontiaLogPaths {
    pub log_dir: PathBuf,
    pub runtime_log: PathBuf,
}

impl PontiaLogPaths {
    pub fn client_hook_log(&self, file_name: &str) -> PathBuf {
        self.log_dir.join(file_name)
    }
}

pub fn pontia_log_paths(pontia_home: &std::path::Path) -> PontiaLogPaths {
    let paths = paths::log_paths(pontia_home);
    PontiaLogPaths {
        log_dir: paths.log_dir,
        runtime_log: paths.runtime_log,
    }
}

#[cfg(test)]
fn test_tmux_spec() -> TmuxLaunchOptions {
    TmuxLaunchOptions {
        capabilities: pontia_core::client_capabilities::AgentClientCapabilities::generic_default(),
        hook_log: None,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    use super::*;

    #[test]
    fn generic_runtime_starts_in_process_without_tmux_backend() {
        let manager = GenericRuntimeManager;
        let session_id = "sess_generic_in_process".to_string();

        let runtime = manager
            .start_in_process(
                Path::new("/pontia-test-home"),
                RuntimeStartRequest {
                    reasoning_effort: None,
                    launch_mode: Default::default(),
                    mode: Default::default(),
                    model: None,
                    runtime_id: None,
                    session_id: session_id.clone(),
                    client_type: "generic".to_string(),
                    workspace: None,
                    workspace_name: None,
                    handle: None,
                    start_command: None,
                    environment: Default::default(),
                },
                pontia_core::client_capabilities::AgentClientCapabilities::generic_default(),
                0,
            )
            .expect("generic runtime should start");

        assert_eq!(runtime.runtime_kind, "in_process");
        assert_eq!(Some(runtime.runtime_handle.as_str()), runtime.runtime_id());
        assert_eq!(runtime.metadata["backend"], "in_process");
        assert!(runtime.metadata.get("role").is_none());
        assert_eq!(runtime.metadata["in_process_runtime"], true);
        assert!(
            !runtime
                .metadata
                .as_object()
                .unwrap()
                .contains_key("tmux_session")
        );
    }

    #[test]
    fn generic_runtime_uses_the_supplied_runtime_identity() {
        let manager = GenericRuntimeManager;
        let session_id = "sess_1234567890abcdef".to_string();

        let runtime = manager
            .start_in_process(
                Path::new("/pontia-test-home"),
                RuntimeStartRequest {
                    reasoning_effort: None,
                    launch_mode: Default::default(),
                    mode: Default::default(),
                    model: None,
                    runtime_id: Some("runtime_named".into()),
                    session_id,
                    client_type: "generic".to_string(),
                    workspace: None,
                    workspace_name: None,
                    handle: Some("@reviewer".to_string()),
                    start_command: None,
                    environment: Default::default(),
                },
                pontia_core::client_capabilities::AgentClientCapabilities::generic_default(),
                0,
            )
            .expect("generic runtime should start");

        assert_eq!(runtime.runtime_handle, "runtime_named");
    }

    #[test]
    fn generic_runtime_registry_tracks_lifecycle_and_restart_identity() {
        let manager = GenericRuntimeManager;
        let request = RuntimeStartRequest {
            reasoning_effort: None,
            launch_mode: Default::default(),
            mode: Default::default(),
            model: None,
            runtime_id: Some("runtime_lifecycle".into()),
            session_id: "sess_runtime_lifecycle_abcdef12".to_string(),
            client_type: "generic".to_string(),
            workspace: None,
            workspace_name: None,
            handle: None,
            start_command: None,
            environment: Default::default(),
        };

        let first = manager
            .start_in_process(
                Path::new("/pontia-test-home"),
                request.clone(),
                pontia_core::client_capabilities::AgentClientCapabilities::generic_default(),
                0,
            )
            .expect("generic runtime should start");
        assert!(manager.is_alive(&first.runtime_handle));

        manager
            .terminate_session(&first.runtime_handle)
            .expect("terminate generic runtime");
        assert!(!manager.is_alive(&first.runtime_handle));

        let second = manager
            .start_in_process(
                Path::new("/pontia-test-home"),
                request,
                pontia_core::client_capabilities::AgentClientCapabilities::generic_default(),
                1,
            )
            .expect("generic runtime should restart");
        assert_eq!(second.runtime_handle, first.runtime_handle);
        assert!(manager.is_alive(&second.runtime_handle));
        assert_eq!(first.metadata["runtime_id"], second.metadata["runtime_id"]);
        assert_ne!(first.metadata["started_at"], second.metadata["started_at"]);
    }

    #[test]
    fn tmux_runtime_reuses_released_shell_pane_when_requested() {
        let dir = tempfile::tempdir().expect("tempdir");
        let output = dir.path().join("reused.log");
        let session_id = "sess_tmux_reuse_shell".to_string();
        let tmux_session = format!("pontia_test_reuse_manager_{}", std::process::id());
        let status = Command::new("tmux")
            .args(["new-session", "-d", "-s", &tmux_session, "sh"])
            .stderr(Stdio::null())
            .status()
            .expect("spawn tmux");
        assert!(status.success(), "tmux session should start");
        let binding = tmux::pane_binding(&tmux_session).expect("pane binding");
        let manager = GenericRuntimeManager;
        for _ in 0..50 {
            if tmux::is_reusable_shell_pane(&binding.socket_path, &binding.pane_id) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(tmux::is_reusable_shell_pane(
            &binding.socket_path,
            &binding.pane_id,
        ));

        let runtime = manager
            .start_tmux(
                dir.path(),
                RuntimeStartRequest {
                    reasoning_effort: None,
                    launch_mode: Default::default(),
                    mode: Default::default(),
                    model: None,
                    runtime_id: None,
                    session_id: session_id.clone(),
                    client_type: "pi".to_string(),
                    workspace: Some(dir.path().display().to_string()),
                    workspace_name: None,
                    handle: None,
                    start_command: Some(format!("printf reused > {}", output.display())),
                    environment: Default::default(),
                },
                1,
                Some((&binding.socket_path, &binding.pane_id)),
                &crate::test_tmux_spec(),
            )
            .expect("start by reusing pane");

        assert_eq!(runtime.tmux_pane_id(), Some(binding.pane_id.as_str()));
        assert!(runtime.metadata.get("role").is_none());
        for _ in 0..50 {
            if output.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = Command::new("tmux")
            .args(["kill-session", "-t", &tmux_session])
            .stderr(Stdio::null())
            .status();
        assert_eq!(std::fs::read_to_string(output).expect("output"), "reused");
    }
}
