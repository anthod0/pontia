use pontia_agent_control::client_contract::{
    DetectionContext,
    install::{
        AuthGuidance, AuthStatus, ClientInstaller, InstallMethod, InstallProvenance, InstallSpec,
        PrerequisiteStatus, ServiceRestart, managed_writability,
    },
    version,
};
use pontia_runtime::client_operations::{InstallOperation, PackageManager, Phase};
use std::{
    io,
    path::{Path, PathBuf},
};

mod updates;

const PACKAGE: &str = "@openai/codex";
const BINARY: &str = "codex";

pub struct CodexInstaller;

fn cli_version(binary: &Path, path: &str, prefix: &str) -> Option<String> {
    // Inspection is synchronous and may be called from an async runtime.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()?;
                runtime.block_on(async {
                    version::probe(
                        tokio::process::Command::new(binary)
                            .env_clear()
                            .env("PATH", path),
                        prefix,
                    )
                    .await
                })
            })
            .join()
            .expect("version probe panicked")
    })
}

fn verify_staged(binary: &Path) -> io::Result<String> {
    cli_version(
        binary,
        &std::env::var("PATH").unwrap_or_default(),
        "codex-cli ",
    )
    .ok_or_else(|| io::Error::other("Staged executable did not report a version"))
}

fn prerequisite(context: &DetectionContext<'_>, program: &str) -> PrerequisiteStatus {
    check_prerequisite(context, program, false)
}

fn check_prerequisite(
    context: &DetectionContext<'_>,
    program: &str,
    check_version: bool,
) -> PrerequisiteStatus {
    // The package recipe inherits PATH without Pontia's fallback directories.
    let path = context.vars.get("PATH").map(String::as_str);
    let executable = pontia_runtime::executable::find(program, path)
        .ok()
        .flatten();
    let (label, detail, satisfied) = if program == "node" && check_version {
        let version = executable
            .as_ref()
            .and_then(|node| cli_version(node, path?, "v"));
        let sufficient = version
            .as_deref()
            .and_then(|v| semver::Version::parse(v).ok())
            .is_some_and(|v| v >= semver::Version::new(18, 0, 0));
        ("Node.js >= 18", version, sufficient)
    } else {
        (
            program,
            executable.as_ref().map(|p| p.display().to_string()),
            executable.is_some(),
        )
    };
    PrerequisiteStatus {
        id: program.into(),
        label: label.into(),
        required: true,
        satisfied,
        detected_detail: detail,
        missing_hint: (!satisfied)
            .then(|| format!("Install {label} and make it available on PATH.")),
    }
}

fn provenance(context: &DetectionContext<'_>) -> InstallProvenance {
    let path = match crate::setup::find_executable(context.search_path()) {
        Ok(Some(path)) => path,
        Ok(None) => return InstallProvenance::NotInstalled,
        Err(_) => return InstallProvenance::ExternalUnmanaged,
    };
    InstallProvenance::detect(context, &path, BINARY, Some(PACKAGE), |real, home| {
        real == home.join(".local/bin/codex")
            || real.starts_with(home.join(".codex/packages/standalone/releases"))
    })
}

fn managed_methods(context: &DetectionContext, check_node: bool) -> Vec<InstallMethod> {
    let node = check_prerequisite(context, "node", check_node);

    let preferred = pontia_runtime::client_operations::managed_method(context.pontia_home, BINARY);
    [("npm_managed", "npm"), ("bun_managed", "bun")]
        .into_iter()
        .map(|(id, manager)| InstallMethod {
            id: id.into(),
            label: format!("Managed {manager} install"),
            recommended: preferred
                .as_deref()
                .map_or(manager == "npm", |method| method == id),
            supported_on_platform: cfg!(any(target_os = "macos", target_os = "linux"))
                && cfg!(any(target_arch = "x86_64", target_arch = "aarch64")),
            source_summary: format!("npm: {PACKAGE}"),
            target_summary: context
                .pontia_home
                .join("tools/codex")
                .display()
                .to_string(),
            prerequisites: vec![
                managed_writability(context, BINARY),
                node.clone(),
                prerequisite(context, manager),
            ],
        })
        .collect()
}

impl CodexInstaller {
    fn install_spec(context: &DetectionContext<'_>, check_node: bool) -> InstallSpec {
        let keys = ["OPENAI_API_KEY"];
        let directory = context
            .vars
            .get("CODEX_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                context
                    .vars
                    .get("HOME")
                    .map(|h| Path::new(h).join(".codex"))
            });
        let configured = keys
            .iter()
            .any(|key| context.vars.get(*key).is_some_and(|s| !s.is_empty()))
            || directory
                .filter(|d| d.is_absolute())
                .and_then(|d| d.join("auth.json").metadata().ok())
                .is_some_and(|m| m.is_file() && m.len() > 0);
        let provenance = provenance(context);
        let methods = match provenance {
            InstallProvenance::PontiaManaged | InstallProvenance::NotInstalled => {
                managed_methods(context, check_node)
            }
            _ => updates::external_method(provenance, context)
                .into_iter()
                .collect(),
        };
        let login_binary = match provenance {
            InstallProvenance::NotInstalled | InstallProvenance::PontiaManaged => {
                let path = context.pontia_home.join("tools/bin/codex");
                format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
            }
            _ => BINARY.to_owned(),
        };
        InstallSpec {
            provenance,
            methods,
            auth: AuthGuidance {
                status: if configured {
                    AuthStatus::Configured
                } else {
                    AuthStatus::Unknown
                },
                login_command: Some(format!("{login_binary} login")),
                headless_login_command: Some(format!("{login_binary} login --device-auth")),
                env_vars: keys.into_iter().map(String::from).collect(),
                docs_url: Some("https://developers.openai.com/codex/auth/".into()),
            },
        }
    }
}

impl ClientInstaller for CodexInstaller {
    fn client_type(&self) -> &'static str {
        BINARY
    }
    fn client_key(&self) -> &'static str {
        "default"
    }
    fn inspect(&self, context: &DetectionContext<'_>) -> InstallSpec {
        Self::install_spec(context, true)
    }

    fn inspect_passive(&self, context: &DetectionContext<'_>) -> InstallSpec {
        Self::install_spec(context, false)
    }

    fn service_restart(&self) -> Option<ServiceRestart> {
        Some(crate::setup::restart_daemon)
    }

    fn latest_url(&self, context: &DetectionContext<'_>) -> Option<String> {
        let source = provenance(context);
        // A formula may come from a third-party tap with its own release history.
        if source == InstallProvenance::HomebrewFormula {
            return None;
        }
        Some(if source == InstallProvenance::HomebrewCask {
            "https://formulae.brew.sh/api/cask/codex.json".into()
        } else {
            pontia_agent_control::client_contract::install::updates::npm_latest(context, PACKAGE)
        })
    }

    fn upgrade_method<'a>(&self, spec: &'a InstallSpec) -> Result<&'a InstallMethod, String> {
        match spec.provenance {
            InstallProvenance::NotInstalled => Err("Codex is not installed".into()),
            InstallProvenance::ExternalUnmanaged => {
                Err("Upgrade Codex using the tool that installed this executable".into())
            }
            _ => spec
                .select_method(None)
                .filter(|m| m.ready())
                .ok_or_else(|| {
                    "The package manager or a writable installation directory is required".into()
                }),
        }
    }

    fn install(&self, method_id: &str, operation: &mut InstallOperation) -> io::Result<()> {
        if operation.action() == pontia_runtime::client_operations::Action::Upgrade
            && !matches!(method_id, "bun_managed" | "npm_managed")
        {
            return updates::upgrade_external(self, method_id, operation);
        }
        self.install_with(
            method_id,
            operation,
            &std::env::vars().collect(),
            |manager, op| {
                op.install_package(manager, BINARY, PACKAGE, BINARY, false, verify_staged)
            },
        )
    }
}

impl CodexInstaller {
    fn install_with(
        &self,
        method_id: &str,
        operation: &mut InstallOperation,
        vars: &std::collections::HashMap<String, String>,
        install_package: impl FnOnce(PackageManager, &mut InstallOperation) -> io::Result<()>,
    ) -> io::Result<()> {
        let manager = match method_id {
            "npm_managed" => PackageManager::Npm,
            "bun_managed" => PackageManager::Bun,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Unknown Codex install method",
                ));
            }
        };
        let spec = self.inspect(&DetectionContext {
            vars,
            pontia_home: operation.pontia_home(),
        });
        let expected = match operation.action() {
            pontia_runtime::client_operations::Action::Install => InstallProvenance::NotInstalled,
            pontia_runtime::client_operations::Action::Upgrade => InstallProvenance::PontiaManaged,
        };
        if spec.provenance != expected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Codex is already installed or externally configured",
            ));
        }
        let method = spec
            .methods
            .iter()
            .find(|m| m.id == method_id)
            .expect("registered install method");
        if !method.supported_on_platform {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unsupported Codex platform",
            ));
        }
        for p in &method.prerequisites {
            if let Some(hint) = &p.missing_hint {
                if p.required {
                    return Err(io::Error::new(io::ErrorKind::NotFound, hint.clone()));
                }
                operation.log(hint)?;
            }
        }
        if operation.action() == pontia_runtime::client_operations::Action::Upgrade {
            operation.set_from_version(cli_version(
                &operation.pontia_home().join("tools/bin").join(BINARY),
                vars.get("PATH").map(String::as_str).unwrap_or_default(),
                "codex-cli ",
            ));
        }
        operation.advance(operation.action().phase())?;
        install_package(manager, operation)?;
        operation.advance(Phase::Verifying)?;
        let binary = operation.pontia_home().join("tools/bin/codex");
        let version = cli_version(
            &binary,
            vars.get("PATH").map(String::as_str).unwrap_or_default(),
            "codex-cli ",
        )
        .ok_or_else(|| io::Error::other("Installed Codex did not report a version"))?;
        operation.verified_version(version.clone());
        operation.log(&format!("Installed Codex {version}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_runtime::client_operations::{self, Status};
    use std::{
        collections::HashMap,
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn verifies_the_published_command_before_reporting_success() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let node = bin.join("node");
        fs::write(&node, "#!/bin/sh\necho v22.19.0").unwrap();
        fs::set_permissions(&node, fs::Permissions::from_mode(0o700)).unwrap();
        symlink("/bin/true", bin.join("npm")).unwrap();
        let vars = HashMap::from([("PATH".into(), bin.display().to_string())]);
        let installer = CodexInstaller;
        for (version, expected) in [
            ("invalid", Status::Failed),
            ("codex-cli 1.2.3", Status::Succeeded),
        ] {
            let home = root.path().join(version);
            let state = client_operations::run(&home, BINARY, "default", "npm_managed", |op| {
                installer.install_with("npm_managed", op, &vars, |manager, _| {
                    assert!(matches!(manager, PackageManager::Npm));
                    let bin = home.join("tools/bin");
                    fs::create_dir_all(&bin)?;
                    let command = bin.join(BINARY);
                    fs::write(
                        &command,
                        format!("#!/bin/sh\n[ \"$1\" = --version ] && echo '{version}'"),
                    )?;
                    fs::set_permissions(&command, fs::Permissions::from_mode(0o700))
                })
            })
            .unwrap();
            assert_eq!(state.status, expected, "{:?}", state.error);
        }
    }
}
