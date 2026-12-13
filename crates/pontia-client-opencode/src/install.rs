use pontia_agent_control::client_contract::install::updates::{self, UpgradeCommand};
use pontia_agent_control::client_contract::{
    DetectionContext,
    install::{
        AuthGuidance, AuthStatus, ClientInstaller, InstallMethod, InstallProvenance, InstallSpec,
        PrerequisiteStatus, ServiceRestart,
    },
};
use pontia_runtime::client_operations::{InstallOperation, Phase, ScriptSource};
use std::io;

const PACKAGE: &str = "@opencode/cli";
const FORMULA: &str = "anomalyco/tap/opencode-v2";
const SOURCE: ScriptSource = ScriptSource {
    url: "https://opencode.ai/v2/install",
    allowed_hosts: &[
        "opencode.ai",
        "github.com",
        "raw.githubusercontent.com",
        "objects.githubusercontent.com",
    ],
};

pub struct OpenCodeInstaller;

fn prerequisite(
    context: &DetectionContext<'_>,
    id: &str,
    label: &str,
    commands: &[&str],
) -> PrerequisiteStatus {
    let path = commands.iter().find_map(|command| {
        pontia_runtime::executable::find(command, context.vars.get("PATH").map(String::as_str))
            .ok()
            .flatten()
    });
    PrerequisiteStatus {
        id: id.into(),
        label: label.into(),
        required: true,
        satisfied: path.is_some(),
        detected_detail: path.as_ref().map(|path| path.display().to_string()),
        missing_hint: path.is_none().then(|| format!("Install {label}")),
    }
}

fn provenance(context: &DetectionContext<'_>) -> InstallProvenance {
    let path = match crate::setup::find_executable(context) {
        Ok(Some(path)) => path,
        Ok(None) => return InstallProvenance::NotInstalled,
        Err(_) => return InstallProvenance::ExternalUnmanaged,
    };
    InstallProvenance::detect(context, &path, "opencode", Some(PACKAGE), |real, home| {
        real == home.join(".local/bin/opencode") || real.starts_with(home.join(".opencode/bin"))
    })
}

fn external_upgrade(source: InstallProvenance, binary: &std::path::Path) -> Option<UpgradeCommand> {
    match source {
        InstallProvenance::VendorNative => Some(UpgradeCommand::Native {
            args: &["upgrade"],
            env: &[],
        }),
        InstallProvenance::HomebrewFormula => {
            let real = binary.canonicalize().ok()?;
            if real.ancestors().any(|p| p.ends_with("Cellar/opencode-v2")) {
                Some(UpgradeCommand::Formula(FORMULA))
            } else if real.ancestors().any(|p| p.ends_with("Cellar/opencode")) {
                Some(UpgradeCommand::Formula("opencode"))
            } else {
                None
            }
        }
        InstallProvenance::NpmGlobal => Some(UpgradeCommand::Npm {
            package: PACKAGE,
            ignore_scripts: false,
        }),
        InstallProvenance::BunGlobal => Some(UpgradeCommand::Bun(PACKAGE)),
        InstallProvenance::PnpmGlobal => Some(UpgradeCommand::Pnpm(PACKAGE)),
        _ => None,
    }
}

impl ClientInstaller for OpenCodeInstaller {
    fn client_type(&self) -> &'static str {
        "opencode"
    }

    fn client_key(&self) -> &'static str {
        "default"
    }

    fn inspect(&self, context: &DetectionContext<'_>) -> InstallSpec {
        let platform = cfg!(any(target_os = "linux", target_os = "macos"));
        let provenance = provenance(context);
        let methods = if provenance == InstallProvenance::NotInstalled {
            vec![
                InstallMethod {
                    id: "vendor_native".into(),
                    label: "Official OpenCode v2 installer".into(),
                    recommended: true,
                    supported_on_platform: platform,
                    source_summary: SOURCE.url.into(),
                    target_summary: "~/.opencode/bin/opencode".into(),
                    prerequisites: vec![
                        prerequisite(context, "shell", "a POSIX shell", &["sh", "bash"]),
                        prerequisite(context, "download", "curl or wget", &["curl", "wget"]),
                    ],
                },
                InstallMethod {
                    id: "npm_global".into(),
                    label: "Global npm install".into(),
                    recommended: false,
                    supported_on_platform: platform,
                    source_summary: format!("npm: {PACKAGE}"),
                    target_summary: "npm global bin directory".into(),
                    prerequisites: vec![prerequisite(context, "npm", "npm", &["npm"])],
                },
                InstallMethod {
                    id: "homebrew".into(),
                    label: "Homebrew install".into(),
                    recommended: false,
                    supported_on_platform: cfg!(target_os = "macos"),
                    source_summary: format!("Homebrew: {FORMULA}"),
                    target_summary: "Homebrew prefix".into(),
                    prerequisites: vec![prerequisite(context, "brew", "Homebrew", &["brew"])],
                },
            ]
        } else {
            crate::setup::find_executable(context)
                .ok()
                .flatten()
                .and_then(|binary| external_upgrade(provenance, &binary)?.inspect(context, &binary))
                .into_iter()
                .collect()
        };
        InstallSpec {
            provenance,
            methods,
            auth: AuthGuidance {
                status: AuthStatus::Unknown,
                login_command: Some("opencode auth login".into()),
                headless_login_command: None,
                env_vars: Vec::new(),
                docs_url: Some("https://opencode.ai/docs/providers".into()),
            },
        }
    }

    fn upgrade_method<'a>(&self, spec: &'a InstallSpec) -> Result<&'a InstallMethod, String> {
        updates::method(spec)
    }

    fn service_restart(&self) -> Option<ServiceRestart> {
        Some(crate::setup::restart_service)
    }

    fn latest_url(&self, context: &DetectionContext<'_>) -> Option<String> {
        match provenance(context) {
            InstallProvenance::VendorNative => {
                Some("https://opencode.ai/update/api/latest/cli/npm".into())
            }
            InstallProvenance::HomebrewFormula => {
                let binary = crate::setup::find_executable(context).ok()??;
                match external_upgrade(InstallProvenance::HomebrewFormula, &binary)? {
                    UpgradeCommand::Formula("opencode") => {
                        Some("https://formulae.brew.sh/api/formula/opencode.json".into())
                    }
                    _ => Some("https://opencode.ai/update/api/latest/cli/homebrew".into()),
                }
            }
            InstallProvenance::NotInstalled
            | InstallProvenance::NpmGlobal
            | InstallProvenance::BunGlobal
            | InstallProvenance::PnpmGlobal => Some(updates::npm_latest(context, PACKAGE)),
            _ => None,
        }
    }

    fn install(&self, method_id: &str, operation: &mut InstallOperation) -> io::Result<()> {
        let vars = std::env::vars().collect();
        if operation.action() == pontia_runtime::client_operations::Action::Upgrade {
            let context = DetectionContext {
                vars: &vars,
                pontia_home: operation.pontia_home(),
            };
            let binary = crate::setup::find_executable(&context)
                .map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("OpenCode executable unavailable"))?;
            let command = external_upgrade(provenance(&context), &binary)
                .ok_or_else(|| io::Error::other("Upgrade with the original installer"))?;
            command.run(method_id, operation, binary.clone(), "", &vars, &[])?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            if !runtime.block_on(crate::setup::supports_v2(&binary, &vars)) {
                return Err(io::Error::other(
                    "Upgraded OpenCode does not provide the v2 service API",
                ));
            }
            return Ok(());
        }
        self.install_with(
            method_id,
            operation,
            &vars,
            |method, operation| match method {
                "vendor_native" => operation.install_script(&SOURCE),
                "npm_global" => operation.install_global_npm_package(PACKAGE),
                "homebrew" => operation.install_homebrew_formula(FORMULA),
                _ => unreachable!("install method was selected from the inspected specification"),
            },
        )
    }
}

impl OpenCodeInstaller {
    fn install_with(
        &self,
        method_id: &str,
        operation: &mut InstallOperation,
        vars: &std::collections::HashMap<String, String>,
        install: impl FnOnce(&str, &InstallOperation) -> io::Result<()>,
    ) -> io::Result<()> {
        let context = DetectionContext {
            vars,
            pontia_home: operation.pontia_home(),
        };
        let spec = self.inspect(&context);
        if spec.provenance != InstallProvenance::NotInstalled {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "OpenCode is already installed or externally configured",
            ));
        }
        let method = spec
            .methods
            .iter()
            .find(|method| method.id == method_id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Unknown install method"))?;
        if !method.ready() {
            return Err(io::Error::other(format!(
                "OpenCode install method is unavailable: {}",
                method
                    .prerequisites
                    .iter()
                    .filter(|prerequisite| prerequisite.required && !prerequisite.satisfied)
                    .map(|prerequisite| prerequisite.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        operation.advance(Phase::Installing)?;
        install(method_id, operation)?;
        operation.advance(Phase::Verifying)?;
        let context = DetectionContext {
            vars,
            pontia_home: operation.pontia_home(),
        };
        let path = crate::setup::find_executable(&context)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("Cannot find opencode after installation"))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let version = runtime
            .block_on(async {
                if !crate::setup::supports_v2(&path, vars).await {
                    return None;
                }
                context.cli_version(&path, "").await
            })
            .ok_or_else(|| {
                io::Error::other("Installed OpenCode does not provide the v2 service API")
            })?;
        operation.verified_version(version.clone());
        operation.log(&format!("Installed OpenCode {version}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_runtime::client_operations::{Status, run};
    use std::path::Path;
    use std::{collections::HashMap, fs, os::unix::fs::PermissionsExt};

    fn script(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn every_install_method_runs_then_verifies_v2_capabilities() {
        let methods = if cfg!(target_os = "macos") {
            &["vendor_native", "npm_global", "homebrew"][..]
        } else {
            &["vendor_native", "npm_global"][..]
        };
        for method in methods {
            let root = tempfile::tempdir().unwrap();
            let home = root.path().join("home");
            let bin = root.path().join("bin");
            fs::create_dir(&home).unwrap();
            fs::create_dir(&bin).unwrap();
            for prerequisite in ["sh", "curl", "npm", "brew"] {
                script(&bin.join(prerequisite), "exit 0");
            }
            let vars = HashMap::from([
                ("HOME".into(), home.display().to_string()),
                ("PATH".into(), bin.display().to_string()),
            ]);
            let pontia = root.path().join("pontia");
            let selected = std::cell::RefCell::new(None);

            let state = run(&pontia, "opencode", "default", method, |operation| {
                OpenCodeInstaller.install_with(method, operation, &vars, |method, _| {
                    selected.replace(Some(method.to_string()));
                    let target = home.join(if method == "vendor_native" {
                        ".opencode/bin"
                    } else {
                        ".local/bin"
                    });
                    fs::create_dir_all(&target)?;
                    script(
                        &target.join("opencode"),
                        r#"if [ "$1" = "--version" ]; then echo 2.4.3; exit 0; fi
if [ "$1" = "service" ] && { [ "$2" = "start" ] || [ "$2" = "status" ]; } && [ "$3" = "--help" ]; then exit 0; fi
exit 2"#,
                    );
                    Ok(())
                })
            })
            .unwrap();

            assert_eq!(
                state.status,
                Status::Succeeded,
                "{method}: {:?}",
                state.error
            );
            assert_eq!(selected.into_inner().as_deref(), Some(*method));
        }
    }

    #[test]
    fn install_fails_verification_for_a_v1_binary() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let bin = root.path().join("bin");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&bin).unwrap();
        for prerequisite in ["sh", "curl"] {
            script(&bin.join(prerequisite), "exit 0");
        }
        let vars = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("PATH".into(), bin.display().to_string()),
        ]);
        let state = run(
            root.path(),
            "opencode",
            "default",
            "vendor_native",
            |operation| {
                OpenCodeInstaller.install_with("vendor_native", operation, &vars, |_, _| {
                    let target = home.join(".local/bin");
                    fs::create_dir_all(&target)?;
                    script(
                        &target.join("opencode"),
                        r#"[ "$1" = "--version" ] && { echo 1.0.0; exit 0; }
exit 2"#,
                    );
                    Ok(())
                })
            },
        )
        .unwrap();

        assert_eq!(state.status, Status::Failed);
        assert!(
            state
                .error
                .unwrap()
                .contains("does not provide the v2 service API")
        );
    }
}
