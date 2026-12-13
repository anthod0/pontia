use super::*;
use pontia_core::Error;
use pontia_runtime::client_operations::{Phase, writable_directory};
use reqwest::header::{ETAG, IF_NONE_MATCH};
use std::{collections::HashMap, path::PathBuf, process::Command, time::Duration};

pub(super) async fn latest(
    url: &str,
    etag: Option<&str>,
) -> pontia_core::Result<Option<(String, Option<String>)>> {
    const LIMIT: usize = 256 * 1024;
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(io::Error::other)?;
    let mut request = http.get(url);
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    let mut response = request
        .send()
        .await
        .map_err(|e| io::Error::other(e.without_url()))?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED && etag.is_some() {
        return Ok(None);
    }
    response
        .error_for_status_ref()
        .map_err(|e| io::Error::other(e.without_url()))?;
    let mut body = Vec::new();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|e| io::Error::other(e.without_url()))?
    {
        if bytes.len() > LIMIT - body.len() {
            return Err(Error::Domain(
                "Client version response exceeds 256 KiB".into(),
            ));
        }
        body.extend_from_slice(&bytes);
    }
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Release {
        Package { version: String },
        Formula { versions: FormulaVersions },
    }
    #[derive(serde::Deserialize)]
    struct FormulaVersions {
        stable: String,
    }
    let version = match serde_json::from_slice(&body)? {
        Release::Package { version }
        | Release::Formula {
            versions: FormulaVersions { stable: version },
        } => version,
    };
    semver::Version::parse(&version).map_err(io::Error::other)?;
    let tag = response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    Ok(Some((version, tag)))
}

pub fn npm_latest(context: &DetectionContext<'_>, package: &str) -> String {
    let registry = context
        .vars
        .get("NPM_CONFIG_REGISTRY")
        .map_or("https://registry.npmjs.org", String::as_str);
    format!("{}/{package}/latest", registry.trim_end_matches('/'))
}

pub fn method(spec: &InstallSpec) -> Result<&InstallMethod, String> {
    if spec.provenance == InstallProvenance::NotInstalled {
        return Err("Client is not installed".into());
    }
    let method = spec
        .select_method(None)
        .ok_or("Upgrade this installation with its original package manager")?;
    if let Some(prerequisite) = method
        .prerequisites
        .iter()
        .find(|p| p.required && !p.satisfied)
    {
        return Err(prerequisite
            .missing_hint
            .clone()
            .unwrap_or_else(|| prerequisite.label.clone()));
    }
    method
        .ready()
        .then_some(method)
        .ok_or_else(|| "Upgrade is unavailable on this platform".into())
}

fn directory_env<'a>(
    vars: &'a HashMap<String, String>,
    path_variables: &'a [&'a str],
) -> impl Iterator<Item = (&'a str, &'a str)> {
    [
        "PNPM_HOME",
        "BUN_INSTALL",
        "HOMEBREW_PREFIX",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
    ]
    .into_iter()
    .chain(path_variables.iter().copied())
    .filter_map(|key| vars.get(key).map(|value| (key, value.as_str())))
}

fn version_command(
    binary: &Path,
    vars: &HashMap<String, String>,
    path_variables: &[&str],
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(binary);
    command
        .env_clear()
        .envs(directory_env(vars, path_variables));
    for key in ["HOME", "PATH"] {
        if let Some(value) = vars.get(key) {
            command.env(key, value);
        }
    }
    command
}

pub fn cli_version(
    binary: &Path,
    vars: &HashMap<String, String>,
    prefix: &str,
    path_variables: &[&str],
) -> Option<String> {
    // Inspection is synchronous and may be called from an async runtime.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()?;
                runtime.block_on(super::super::version::probe(
                    &mut version_command(binary, vars, path_variables),
                    prefix,
                ))
            })
            .join()
            .expect("version probe panicked")
    })
}

pub enum UpgradeCommand {
    Native {
        args: &'static [&'static str],
        env: &'static [(&'static str, &'static str)],
    },
    Npm {
        package: &'static str,
        ignore_scripts: bool,
    },
    Bun(&'static str),
    Pnpm(&'static str),
    Formula(&'static str),
    Cask(&'static str),
}

impl UpgradeCommand {
    fn manager(&self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Native { .. } => ("vendor_native", None),
            Self::Npm { .. } => ("npm_global", Some("npm")),
            Self::Bun(_) => ("bun_global", Some("bun")),
            Self::Pnpm(_) => ("pnpm_global", Some("pnpm")),
            Self::Formula(_) | Self::Cask(_) => ("homebrew", Some("brew")),
        }
    }

    pub fn inspect(&self, context: &DetectionContext<'_>, binary: &Path) -> Option<InstallMethod> {
        let (id, manager) = self.manager();
        let real = binary.canonicalize().ok()?;
        let mut prerequisites = Vec::new();
        if let Some(program) = manager {
            let path = pontia_runtime::executable::find(
                program,
                context.vars.get("PATH").map(String::as_str),
            )
            .ok()
            .flatten();
            prerequisites.push(PrerequisiteStatus {
                id: program.into(),
                label: program.into(),
                required: true,
                satisfied: path.is_some(),
                detected_detail: path.as_ref().map(|p| p.display().to_string()),
                missing_hint: path
                    .is_none()
                    .then(|| format!("Install {program} and make it available on PATH")),
            });
        }
        let directory = real
            .ancestors()
            .find(|p| p.ends_with("node_modules"))
            .or(real.parent())?;
        let writable =
            writable_directory(directory) && binary.parent().is_some_and(writable_directory);
        prerequisites.push(PrerequisiteStatus {
            id: "writable".into(),
            label: "Writable installation".into(),
            required: true,
            satisfied: writable,
            detected_detail: Some(directory.display().to_string()),
            missing_hint: (!writable)
                .then(|| format!("Write access required in {}", directory.display())),
        });
        let program =
            manager.unwrap_or_else(|| binary.file_name().and_then(|s| s.to_str()).unwrap_or(id));
        Some(InstallMethod {
            id: id.into(),
            label: format!("Upgrade with {program}"),
            recommended: true,
            supported_on_platform: true,
            source_summary: program.into(),
            target_summary: binary.display().to_string(),
            prerequisites,
        })
    }

    fn command(&self, binary: &Path) -> io::Result<Command> {
        let mut cmd = Command::new(self.manager().1.map(Path::new).unwrap_or(binary));
        match self {
            Self::Native { args, env } => {
                cmd.args(*args).envs(env.iter().copied());
            }
            Self::Npm {
                package,
                ignore_scripts,
            } => {
                let real = binary.canonicalize()?;
                let prefix = real
                    .ancestors()
                    .find(|p| p.ends_with("lib/node_modules"))
                    .and_then(Path::parent)
                    .and_then(Path::parent)
                    .ok_or_else(|| io::Error::other("Cannot locate npm installation prefix"))?;
                cmd.env("npm_config_prefix", prefix)
                    .args(["install", "--global"]);
                if *ignore_scripts {
                    cmd.arg("--ignore-scripts");
                }
                cmd.arg(format!("{package}@latest"));
            }
            Self::Bun(package) | Self::Pnpm(package) => {
                cmd.args(["add", "--global"])
                    .arg(format!("{package}@latest"));
            }
            Self::Cask(name) => {
                cmd.args(["upgrade", "--cask", name]);
            }
            Self::Formula(name) => {
                cmd.args(["upgrade", "--formula", name]);
            }
        }
        Ok(cmd)
    }

    pub fn run(
        &self,
        method_id: &str,
        op: &mut InstallOperation,
        binary: PathBuf,
        prefix: &str,
        vars: &HashMap<String, String>,
        path_variables: &[&str],
    ) -> io::Result<()> {
        let context = DetectionContext {
            vars,
            pontia_home: op.pontia_home(),
        };
        let method = self
            .inspect(&context, &binary)
            .filter(|m| m.id == method_id && m.ready())
            .ok_or_else(|| {
                io::Error::other("Installation source or upgrade prerequisites changed")
            })?;
        let mut cmd = self.command(&binary)?;
        cmd.envs(directory_env(vars, path_variables));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let version = || {
            runtime
                .block_on(super::super::version::probe(
                    &mut version_command(&binary, vars, path_variables),
                    prefix,
                ))
                .ok_or_else(|| {
                    io::Error::other(format!("Could not verify {} --version", binary.display()))
                })
        };
        op.set_from_version(Some(version()?));
        op.advance(Phase::Upgrading)?;
        op.log(&method.label)?;
        op.run_package_command(&mut cmd)?;
        op.advance(Phase::Verifying)?;
        op.verified_version(version()?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probes_forward_declared_and_shared_paths_but_strip_session_variables() {
        let vars = HashMap::from([
            ("CLIENT_HOME".into(), "/custom".into()),
            ("OTHER_HOME".into(), "/other".into()),
            ("PNPM_HOME".into(), "/pnpm".into()),
            ("PONTIA_SESSION_TOKEN".into(), "parent".into()),
        ]);
        let mut command = version_command(
            Path::new("/bin/sh"),
            &vars,
            &["CLIENT_HOME", "PONTIA_SESSION_TOKEN"],
        );
        command.args([
            "-c",
            r#"test "$CLIENT_HOME:$PNPM_HOME" = /custom:/pnpm &&
            test -z "${OTHER_HOME+x}${PONTIA_SESSION_TOKEN+x}" && echo 1.2.3"#,
        ]);
        assert_eq!(
            crate::client_contract::version::probe(&mut command, "")
                .await
                .as_deref(),
            Some("1.2.3")
        );
    }
}
