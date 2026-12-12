use pontia_agent_control::client_contract::{
    ClientIntegration, ClientOperation, ClientSetup, DetectionContext, PreparedClientIntegration,
    PreparedClientUninstall,
};
use pontia_runtime::local_service::{CommandRunner, DefinitionStore};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub fn integration(version: &str) -> Arc<dyn ClientIntegration> {
    Arc::new(Integration {
        version: version.into(),
    })
}

pub(crate) fn node() -> std::ffi::OsString {
    std::env::var_os("PONTIA_CLAUDE_NODE_PATH").unwrap_or_else(|| "node".into())
}

const HOST_PACKAGE: &str = "node_modules/@pontia/claude-client";
const HOST_ENTRY: &str = "dist/src/main.js";

fn host_manifest(root: &Path) -> PathBuf {
    root.join("clients/claude-client")
        .join(HOST_PACKAGE)
        .join("package.json")
}

pub(crate) fn host_path(root: &Path) -> PathBuf {
    root.join("clients/claude-client")
        .join(HOST_PACKAGE)
        .join(HOST_ENTRY)
}

pub(crate) fn detect(
    context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    configured_host: Option<&Path>,
) -> pontia_agent_control::client_contract::ClientDetection {
    use pontia_agent_control::client_contract::{ClientDetection, DetectionStatus};
    let native = context.command("claude");
    let host = configured_host
        .map(Path::to_path_buf)
        .unwrap_or_else(|| host_path(context.pontia_home));
    let host_exists = match host.try_exists() {
        Ok(exists) => exists && host.is_file(),
        Err(error) => {
            return ClientDetection::unknown(format!("Cannot inspect {}: {error}", host.display()));
        }
    };
    let node = context.command(
        context
            .vars
            .get("PONTIA_CLAUDE_NODE_PATH")
            .map(String::as_str)
            .unwrap_or("node"),
    );
    if host_exists && node.status == DetectionStatus::Detected {
        return ClientDetection::detected(format!("SDK host: {}", host.display()));
    }
    if native.status == DetectionStatus::Detected {
        return ClientDetection::detected(format!(
            "Claude Code CLI: {}. SDK host requires setup.",
            native.detail.unwrap_or_default()
        ));
    }
    if host_exists {
        return node;
    }
    native
}

struct Integration {
    version: String,
}
struct Prepared {
    version: String,
    node: PathBuf,
    host: Option<PathBuf>,
    root: PathBuf,
    config: PathBuf,
}

impl ClientIntegration for Integration {
    fn prepare_uninstall(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        _runner: &dyn CommandRunner,
    ) -> Result<Option<Box<dyn PreparedClientUninstall>>, String> {
        let root = vars
            .get("PONTIA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home.join(".pontia"));
        let directory = root.join("clients/claude-client");
        match std::fs::symlink_metadata(&directory) {
            Ok(_) => Ok(Some(Box::new(Uninstall(directory)))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }
    fn client_type(&self) -> &'static str {
        "claude-agent"
    }
    fn setup_name(&self) -> &'static str {
        "claude"
    }
    fn detect(
        &self,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        detect(
            context,
            context.vars.get("PONTIA_CLAUDE_HOST_PATH").map(Path::new),
        )
    }
    fn detect_setup_passive<'a>(
        &'a self,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, ClientSetup> {
        Box::pin(async move {
            let host = match context.vars.get("PONTIA_CLAUDE_HOST_PATH") {
                Some(host) => PathBuf::from(host),
                None => {
                    let manifest = host_manifest(context.pontia_home);
                    match std::fs::read(&manifest) {
                        Ok(bytes) => {
                            let package: serde_json::Value = serde_json::from_slice(&bytes)?;
                            if package["version"].as_str().is_none_or(str::is_empty) {
                                return Ok(ClientSetup::Required(format!(
                                    "Missing package version in {}",
                                    manifest.display()
                                )));
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            return Ok(ClientSetup::Required(format!(
                                "Missing Claude SDK host package at {}",
                                manifest.display()
                            )));
                        }
                        Err(error) => return Err(error.into()),
                    }
                    host_path(context.pontia_home)
                }
            };
            match host.metadata() {
                Ok(metadata) if metadata.is_file() && metadata.len() > 0 => {}
                Ok(_) => {
                    return Ok(ClientSetup::Required(format!(
                        "Expected a Claude SDK host file at {}",
                        host.display()
                    )));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(ClientSetup::Required(format!(
                        "Missing Claude SDK host at {}",
                        host.display()
                    )));
                }
                Err(error) => return Err(error.into()),
            }
            let node = context
                .vars
                .get("PONTIA_CLAUDE_NODE_PATH")
                .map(String::as_str)
                .unwrap_or("node");
            match context
                .executable(node)
                .map_err(pontia_core::Error::Domain)?
            {
                Some(_) => Ok(ClientSetup::Initialized),
                None => Ok(ClientSetup::Required(format!(
                    "Missing Node runtime: {node}"
                ))),
            }
        })
    }
    fn skipped_summary(&self) -> Vec<String> {
        vec!["Skip Claude Code".into()]
    }
    fn service_path_variables(&self) -> &'static [&'static str] {
        &[
            "PONTIA_CLAUDE_NODE_PATH",
            "PONTIA_CLAUDE_HOST_PATH",
            "CLAUDE_CONFIG_DIR",
        ]
    }
    fn prepare(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        runner: &dyn CommandRunner,
    ) -> Result<Box<dyn PreparedClientIntegration>, String> {
        let configured = vars.get("PONTIA_CLAUDE_NODE_PATH");
        let program = configured.map(String::as_str).unwrap_or("node");
        // Resolve the same runtime into the service environment, including version-manager installs.
        let output = runner.run(program, &["-p".into(), "process.execPath".into()])?;
        let node = PathBuf::from(output.stdout.trim());
        if output.code != 0 || !node.is_absolute() {
            return Err("Install Node.js LTS and make node available on PATH".into());
        }
        let host = vars.get("PONTIA_CLAUDE_HOST_PATH").map(PathBuf::from);
        let root = vars
            .get("PONTIA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home.join(".pontia"));
        let config = vars
            .get("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_home.join(".claude"));
        if host.as_ref().is_some_and(|path| !path.is_absolute())
            || !config.is_absolute()
            || !root.is_absolute()
        {
            return Err("Claude Code host and configuration paths must be absolute".into());
        }
        Ok(Box::new(Prepared {
            version: self.version.clone(),
            node,
            host,
            root,
            config,
        }))
    }
}

struct Uninstall(PathBuf);

impl PreparedClientUninstall for Uninstall {
    fn summary(&self) -> Vec<String> {
        vec![format!("Remove Claude integration: {}", self.0.display())]
    }

    fn uninstall(&self, _runner: &dyn CommandRunner) -> Result<(), String> {
        match std::fs::remove_dir_all(&self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("failed to remove {}: {error}", self.0.display())),
        }
    }
}

impl PreparedClientIntegration for Prepared {
    fn summary(&self) -> Vec<String> {
        vec!["Configure the Claude Code integration".into()]
    }
    fn preflight(&self, runner: &dyn CommandRunner) -> Result<(), String> {
        if let Some(host) = &self.host {
            return self.check_host(host, runner);
        }
        if self.managed_host_is_ready(runner)? {
            return Ok(());
        }
        if runner.run_status("npm", &["--version".into()])? != 0 {
            return Err("Install Node.js LTS and npm before setting up Claude Code".into());
        }
        Ok(())
    }
    fn install(&self, runner: &dyn CommandRunner, _: &dyn DefinitionStore) -> Result<(), String> {
        if let Some(host) = &self.host {
            return self.check_host(host, runner);
        }
        if self.managed_host_is_ready(runner)? {
            return Ok(());
        }
        let parent = self.root.join("clients");
        std::fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        let stage = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
        let code = runner.run_interactive(
            "npm",
            &[
                "install".into(),
                "--prefix".into(),
                stage
                    .path()
                    .to_str()
                    .ok_or("Client path is not UTF-8")?
                    .into(),
                "--omit=dev".into(),
                "--no-audit".into(),
                "--no-fund".into(),
                format!("@pontia/claude-client@{}", self.version),
            ],
        )?;
        if code != 0 {
            return Err(format!(
                "Claude Code client installation failed with exit code {code}"
            ));
        }
        self.check_host(&stage.path().join(HOST_PACKAGE).join(HOST_ENTRY), runner)?;
        publish_installation(stage.path(), &parent.join("claude-client"))?;
        Ok(())
    }
    fn completion(&self) -> &'static str {
        "Configured Claude Code"
    }
    fn service_environment_paths(&self) -> Vec<(String, PathBuf)> {
        let mut paths = vec![
            ("PONTIA_CLAUDE_NODE_PATH".into(), self.node.clone()),
            ("CLAUDE_CONFIG_DIR".into(), self.config.clone()),
        ];
        if let Some(host) = &self.host {
            paths.push(("PONTIA_CLAUDE_HOST_PATH".into(), host.clone()));
        }
        paths
    }
}

impl Prepared {
    fn managed_host_is_ready(&self, runner: &dyn CommandRunner) -> Result<bool, String> {
        let manifest = host_manifest(&self.root);
        let text = match std::fs::read_to_string(manifest) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.to_string()),
        };
        let current = serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|manifest| manifest["version"].as_str() == Some(&self.version));
        Ok(current && self.check_host(&host_path(&self.root), runner).is_ok())
    }

    fn check_host(&self, host: &Path, runner: &dyn CommandRunner) -> Result<(), String> {
        if !host.is_file() {
            return Err("Claude Code client is missing; run pontia setup claude".into());
        }
        let code = runner.run_status(
            self.node.to_str().ok_or("Node path is not UTF-8")?,
            &[
                host.to_str().ok_or("Host path is not UTF-8")?.into(),
                "preflight".into(),
            ],
        )?;
        if code != 0 {
            return Err("Claude Code dependency check failed; check Node.js LTS and the @pontia/claude-client installation".into());
        }
        Ok(())
    }
}

fn publish_installation(source: &Path, destination: &Path) -> Result<(), String> {
    if !destination.exists() {
        return std::fs::rename(source, destination).map_err(|error| error.to_string());
    }
    for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = destination.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            publish_installation(&entry.path(), &target)?;
        } else {
            std::fs::rename(entry.path(), target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
