use pontia_agent_control::client_contract::install::updates::{self, UpgradeCommand};
use pontia_agent_control::client_contract::{DetectionContext, install::*};
use pontia_runtime::client_operations::{InstallOperation, Phase, ScriptSource};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) struct InstallOptions {
    pub path_variables: &'static [&'static str],
    pub auth_var: Option<&'static str>,
    pub npm: Option<&'static str>,
    pub cask: Option<&'static str>,
    pub publish: bool,
    pub native: fn(&Path, &Path) -> bool,
    pub credentials: fn(&DetectionContext<'_>) -> bool,
    pub legacy_cask: fn(&DetectionContext<'_>, &Path) -> bool,
    pub prerequisites: fn(&DetectionContext<'_>, &mut Vec<PrerequisiteStatus>),
    pub check_install: fn(InstallProvenance) -> io::Result<()>,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            path_variables: &[],
            auth_var: None,
            npm: None,
            cask: None,
            publish: false,
            native: |_, _| false,
            credentials: |_| false,
            legacy_cask: |_, _| false,
            prerequisites: |_, _| {},
            check_install: |_| Ok(()),
        }
    }
}

pub(crate) struct Installer {
    pub latest: fn(&DetectionContext<'_>) -> Option<String>,
    pub options: InstallOptions,
    pub key: &'static str,
    pub binary: &'static str,
    pub target: &'static str,
    pub version_prefix: &'static str,
    pub source: ScriptSource,
    pub login: &'static str,
    pub headless: &'static str,
    pub docs: &'static str,
}

pub fn installers() -> impl Iterator<Item = Arc<dyn ClientInstaller>> {
    builtin().map(|installer| Arc::new(installer) as Arc<dyn ClientInstaller>)
}

fn builtin() -> impl Iterator<Item = Installer> {
    crate::vendors::BUILTINS
        .iter()
        .filter_map(|v| v.hooks.installer.map(|make| make()))
}

impl Installer {
    fn binary_path(&self, context: &DetectionContext<'_>) -> Option<PathBuf> {
        context.executable(self.binary).ok()?.or_else(|| {
            context
                .vars
                .get("HOME")
                .map(|home| Path::new(home).join(self.target))
        })
    }

    fn upgrade_command(&self, source: InstallProvenance) -> Option<UpgradeCommand> {
        match source {
            InstallProvenance::VendorNative => Some(UpgradeCommand::Native {
                args: &["update"],
                env: &[],
            }),
            InstallProvenance::HomebrewCask => self.options.cask.map(UpgradeCommand::Cask),
            InstallProvenance::NpmGlobal => self.options.npm.map(|package| UpgradeCommand::Npm {
                package,
                ignore_scripts: false,
            }),
            _ => None,
        }
    }

    fn provenance(&self, context: &DetectionContext<'_>) -> InstallProvenance {
        if !context
            .vars
            .get("HOME")
            .map(Path::new)
            .is_some_and(Path::is_absolute)
        {
            return InstallProvenance::ExternalUnmanaged;
        }
        let Some(path) = self.binary_path(context) else {
            return InstallProvenance::ExternalUnmanaged;
        };
        if (self.options.legacy_cask)(context, &path) {
            return InstallProvenance::HomebrewCask;
        }
        InstallProvenance::detect(
            context,
            &path,
            self.binary,
            self.options.npm,
            |real, home| real == home.join(self.target) || (self.options.native)(real, home),
        )
    }
}

impl ClientInstaller for Installer {
    fn client_type(&self) -> &'static str {
        "acp"
    }

    fn client_key(&self) -> &'static str {
        self.key
    }

    fn inspect(&self, context: &DetectionContext<'_>) -> InstallSpec {
        let mut prerequisites = vec![
            prerequisite(context, "bash", &["/bin/bash"]),
            prerequisite(context, "curl or wget", &["curl", "wget"]),
        ];
        (self.options.prerequisites)(context, &mut prerequisites);
        let auth_var = self.options.auth_var;
        let configured = auth_var
            .and_then(|key| context.vars.get(key))
            .is_some_and(|v| !v.is_empty())
            || (self.options.credentials)(context);
        let provenance = self.provenance(context);
        let methods = if provenance == InstallProvenance::NotInstalled {
            vec![InstallMethod {
                id: "official_script".into(),
                label: "Official installer script".into(),
                recommended: true,
                supported_on_platform: cfg!(all(
                    any(target_os = "linux", target_os = "macos"),
                    any(target_arch = "x86_64", target_arch = "aarch64")
                )),
                source_summary: self.source.url.into(),
                target_summary: format!("~/{}", self.target),
                prerequisites,
            }]
        } else {
            self.upgrade_command(provenance)
                .and_then(|cmd| cmd.inspect(context, &self.binary_path(context)?))
                .into_iter()
                .collect()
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
                login_command: Some(self.login.into()),
                headless_login_command: Some(self.headless.into()),
                env_vars: auth_var.into_iter().map(String::from).collect(),
                docs_url: Some(self.docs.into()),
            },
        }
    }

    fn upgrade_method<'a>(&self, spec: &'a InstallSpec) -> Result<&'a InstallMethod, String> {
        updates::method(spec)
    }

    fn latest_url(&self, context: &DetectionContext<'_>) -> Option<String> {
        (self.latest)(context)
    }

    fn unavailable_reason(&self) -> &'static str {
        "No public latest-version lookup is available"
    }

    fn install(&self, method_id: &str, operation: &mut InstallOperation) -> io::Result<()> {
        let vars = std::env::vars().collect();
        self.install_with(
            method_id,
            operation,
            &vars,
            InstallOperation::install_script,
        )
    }
}

impl Installer {
    fn install_with(
        &self,
        method_id: &str,
        operation: &mut InstallOperation,
        vars: &HashMap<String, String>,
        run_script: impl FnOnce(&InstallOperation, &ScriptSource) -> io::Result<()>,
    ) -> io::Result<()> {
        let context = DetectionContext {
            vars,
            pontia_home: operation.pontia_home(),
        };
        if operation.action() == pontia_runtime::client_operations::Action::Upgrade {
            let command = self
                .upgrade_command(self.provenance(&context))
                .ok_or_else(|| io::Error::other("Upgrade with the original installer"))?;
            let binary = self
                .binary_path(&context)
                .ok_or_else(|| io::Error::other("Client executable unavailable"))?;
            return command.run(
                method_id,
                operation,
                binary,
                self.version_prefix,
                vars,
                self.options.path_variables,
            );
        }
        let spec = self.inspect(&context);
        let method = spec
            .methods
            .iter()
            .find(|m| m.id == method_id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Unknown install method"))?;
        if !method.supported_on_platform {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unsupported installer platform",
            ));
        }
        if !method.ready() {
            return Err(io::Error::other(format!(
                "Install prerequisites unavailable: {}",
                method
                    .prerequisites
                    .iter()
                    .filter(|p| p.required && !p.satisfied)
                    .map(|p| p.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        if !matches!(
            spec.provenance,
            InstallProvenance::NotInstalled | InstallProvenance::VendorNative
        ) {
            return Err(io::Error::other(
                "Use the original installer to update this executable",
            ));
        }
        (self.options.check_install)(spec.provenance)?;
        operation.advance(Phase::Installing)?;
        run_script(operation, &self.source)?;
        operation.advance(Phase::Verifying)?;
        let context = DetectionContext {
            vars,
            pontia_home: operation.pontia_home(),
        };
        let home = Path::new(&vars["HOME"]);
        let discovered = context.executable(self.binary).map_err(io::Error::other)?;
        let publish = self.options.publish && discovered.is_none();
        if self.provenance(&context) != InstallProvenance::VendorNative {
            return Err(io::Error::other(format!(
                "Missing vendor installation of {}",
                self.binary
            )));
        }
        let path = discovered.unwrap_or_else(|| home.join(self.target));
        let version = updates::cli_version(
            &path,
            vars,
            self.version_prefix,
            self.options.path_variables,
        )
        .ok_or_else(|| io::Error::other(format!("Could not verify {} --version", self.binary)))?;
        if publish {
            let bin = operation.pontia_home().join("tools/bin");
            std::fs::create_dir_all(&bin)?;
            std::os::unix::fs::symlink(home.join(self.target), bin.join(self.binary))?;
        }
        operation.verified_version(version.clone());
        operation.log(&format!("Installed {} {version}", self.binary))
    }
}

pub(crate) fn prerequisite(
    context: &DetectionContext<'_>,
    label: &str,
    commands: &[&str],
) -> PrerequisiteStatus {
    let path = commands.iter().find_map(|cmd| {
        pontia_runtime::executable::find(cmd, context.vars.get("PATH").map(String::as_str))
            .ok()
            .flatten()
    });
    PrerequisiteStatus {
        id: commands[0].trim_start_matches("/bin/").into(),
        label: label.into(),
        required: true,
        satisfied: path.is_some(),
        missing_hint: path.is_none().then(|| format!("Install {label}")),
        detected_detail: path.map(|p| p.display().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vendors::antigravity::install::antigravity_latest_url;
    use pontia_runtime::client_operations::{Status, run};
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn antigravity_manifest_matches_installer_platforms() {
        for (os, arch, musl, platform) in [
            ("macos", "x86_64", false, "darwin_amd64"),
            ("macos", "aarch64", false, "darwin_arm64"),
            ("linux", "x86_64", false, "linux_amd64"),
            ("linux", "aarch64", false, "linux_arm64"),
            ("linux", "x86_64", true, "linux_amd64_musl"),
            ("linux", "aarch64", true, "linux_arm64_musl"),
        ] {
            assert_eq!(
                antigravity_latest_url(os, arch, musl),
                Some(format!(
                    "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{platform}.json"
                ))
            );
        }
        assert_eq!(antigravity_latest_url("windows", "x86_64", false), None);
        assert_eq!(antigravity_latest_url("linux", "riscv64", false), None);
    }

    #[test]
    fn native_upgrades_compare_versions_and_use_vendor_release_feeds() {
        use pontia_runtime::client_operations::{Action, run_action};
        for installer in builtin() {
            let root = tempfile::tempdir().unwrap();
            let binary = root.path().join(installer.target);
            fs::create_dir_all(binary.parent().unwrap()).unwrap();
            crate::test_executable::write_script(
                &binary,
                &format!(
                    r#"test "${{GROK_HOME-}}" = '{2}' || exit 1
case "$*" in
--version) if [ -e '{0}/updated' ]; then echo '{1}2.0.0'; else echo '{1}1.0.0'; fi ;;
update) echo done > '{0}/updated' ;;
*) exit 2 ;;
esac"#,
                    root.path().display(),
                    installer.version_prefix,
                    if installer.key == "grok" {
                        "/custom/grok"
                    } else {
                        ""
                    }
                ),
            )
            .unwrap();
            let vars = HashMap::from([
                ("GROK_HOME".into(), "/custom/grok".into()),
                ("HOME".into(), root.path().display().to_string()),
                (
                    "PATH".into(),
                    binary.parent().unwrap().display().to_string(),
                ),
            ]);
            let context = DetectionContext {
                vars: &vars,
                pontia_home: root.path(),
            };
            assert_eq!(
                installer.latest_url(&context),
                match installer.key {
                    "antigravity" => antigravity_latest_url(
                        std::env::consts::OS,
                        std::env::consts::ARCH,
                        cfg!(target_env = "musl"),
                    ),
                    "grok" => Some("https://registry.npmjs.org/@xai-official/grok/latest".into()),
                    "kiro" => Some(
                        "https://prod.download.cli.kiro.dev/stable/latest/manifest.json".into()
                    ),
                    _ => unreachable!(),
                }
            );
            let spec = installer.inspect(&context);
            let method = installer.upgrade_method(&spec).unwrap();
            let state = run_action(
                root.path(),
                "acp",
                installer.key,
                &method.id,
                Action::Upgrade,
                |op| {
                    installer
                        .install_with(&method.id, op, &vars, |_, _| panic!("unexpected reinstall"))
                },
            )
            .unwrap();
            assert_eq!(state.status, Status::Succeeded, "{:?}", state.error);
            assert_eq!(state.from_version.as_deref(), Some("1.0.0"));
            assert_eq!(state.to_version.as_deref(), Some("2.0.0"));
        }
    }

    #[test]
    fn installs_and_verifies_each_vendor_binary_including_grok_outside_path() {
        for (installer, (target, output)) in builtin().zip([
            (".local/bin/agy", "1.5.15"),
            (".grok/bin/grok", "grok 1.0.92"),
            (".local/bin/kiro-cli", "kiro-cli 3.5.0"),
        ]) {
            let root = tempfile::tempdir().unwrap();
            let pontia = root.path().join("pontia");
            let bin = root.path().join("bin");
            fs::create_dir(&bin).unwrap();
            for tool in ["curl", "unzip", "shasum", "sha256sum"] {
                symlink("/bin/true", bin.join(tool)).unwrap();
            }
            let vars = HashMap::from([
                ("HOME".into(), root.path().display().to_string()),
                ("PATH".into(), bin.display().to_string()),
            ]);
            let state = run(&pontia, "acp", installer.key, "official_script", |op| {
                installer.install_with("official_script", op, &vars, |_, _| {
                    let binary = root.path().join(target);
                    fs::create_dir_all(binary.parent().unwrap())?;
                    crate::test_executable::write_script(
                        &binary,
                        &format!("[ \"$1\" = --version ] && echo '{output}'"),
                    )
                })
            })
            .unwrap();
            assert_eq!(state.status, Status::Succeeded, "{:?}", state.error);
            let context = DetectionContext {
                vars: &vars,
                pontia_home: &pontia,
            };
            let found = context.executable(installer.binary).unwrap().unwrap();
            assert_eq!(found.canonicalize().unwrap(), root.path().join(target));
            symlink("/bin/true", bin.join(installer.binary)).unwrap();
            assert_eq!(
                installer.inspect(&context).provenance,
                InstallProvenance::ExternalUnmanaged
            );
            let refused = run(&pontia, "acp", installer.key, "official_script", |op| {
                installer.install_with("official_script", op, &vars, |_, _| {
                    panic!("attempted to replace external install")
                })
            })
            .unwrap();
            assert_eq!(refused.status, Status::Failed);
        }
    }
}
