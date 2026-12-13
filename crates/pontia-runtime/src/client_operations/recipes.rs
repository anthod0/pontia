use super::{Action, InstallOperation, Phase};
use crate::executable::is_executable;
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::{
    fs,
    io::{self, Read},
    os::unix::{fs::symlink, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const SCRIPT_LIMIT: usize = 2 * 1024 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ManagedInstall {
    pub client: String,
    pub binary: String,
    pub method_id: String,
    #[serde(default)]
    replaces_legacy: bool,
}

pub fn writable_directory(path: &Path) -> bool {
    path.ancestors().find(|p| p.exists()).is_some_and(|dir| {
        dir.is_dir()
            && rustix::fs::access(
                dir,
                rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
            )
            .is_ok()
    })
}

#[derive(Clone, Copy)]
pub struct ScriptSource {
    pub url: &'static str,
    pub allowed_hosts: &'static [&'static str],
}

impl ScriptSource {
    fn permits(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url
                .host_str()
                .is_some_and(|host| self.allowed_hosts.contains(&host))
    }

    fn fetch(self) -> io::Result<impl Read> {
        let url = Url::parse(self.url).map_err(io::Error::other)?;
        if !self.permits(&url) {
            return Err(io::Error::other("Untrusted install script URL"));
        }
        let client = Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .redirect(Policy::custom(move |attempt| {
                if attempt.previous().len() < 5 && self.permits(attempt.url()) {
                    attempt.follow()
                } else {
                    attempt.error("Untrusted redirect or too many redirects")
                }
            }))
            .build()
            .map_err(io::Error::other)?;
        client
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(io::Error::other)
    }
}

#[derive(Clone, Copy)]
pub enum PackageManager {
    Npm,
    Bun,
}

impl InstallOperation {
    fn installing(&self) -> io::Result<()> {
        if self.state.phase != self.action().phase() {
            return Err(io::Error::other(
                "Install recipe requires the installing phase",
            ));
        }
        self.checkpoint()
    }

    pub fn install_script(&self, source: &ScriptSource) -> io::Result<()> {
        self.installing()?;
        self.execute_script(source.fetch()?)
    }

    fn execute_script(&self, reader: impl Read) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        let size = io::copy(&mut reader.take(SCRIPT_LIMIT as u64 + 1), &mut file)?;
        if size > SCRIPT_LIMIT as u64 {
            return Err(io::Error::other("Install script is too large"));
        }
        let text = fs::read_to_string(file.path())?;
        if text.contains('\0') {
            return Err(io::Error::other("Expected a text install script"));
        }
        let shell = match text.lines().next() {
            Some("#!/bin/sh" | "#!/usr/bin/env sh") => "/bin/sh",
            Some("#!/bin/bash" | "#!/usr/bin/bash" | "#!/usr/bin/env bash") => "/bin/bash",
            _ => return Err(io::Error::other("Expected a shell install script")),
        };
        self.run_package_command(Command::new(shell).arg(file.path()).current_dir(&self.home))
    }

    pub fn install_package(
        &mut self,
        manager: PackageManager,
        client: &str,
        package: &str,
        binary: &str,
        ignore_scripts: bool,
        verify: impl FnOnce(&Path) -> io::Result<String>,
    ) -> io::Result<()> {
        self.installing()?;
        for name in [client, binary] {
            if Path::new(name).file_name().and_then(|v| v.to_str()) != Some(name) {
                return Err(io::Error::other(
                    "Invalid install directory or executable name",
                ));
            }
        }
        let tools = self.home.join("tools");
        let bin = tools.join("bin");
        fs::create_dir_all(&bin)?;
        let destination = tools.join(client);
        let link = bin.join(binary);
        let entry = Path::new("node_modules/.bin").join(binary);
        let current = destination.join("current");
        let bin_target = Path::new("..").join(client).join("current").join(&entry);
        let old_release = fs::read_link(&current).ok();
        match self.action() {
            Action::Install => {
                for path in [&destination, &link] {
                    match path.symlink_metadata() {
                        Ok(_) => {
                            return Err(io::Error::new(
                                io::ErrorKind::AlreadyExists,
                                path.display().to_string(),
                            ));
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                        Err(e) => return Err(e),
                    }
                }
            }
            Action::Setup => return Err(io::Error::other("Setup cannot install packages")),
            Action::Upgrade => {
                if destination.symlink_metadata()?.file_type().is_symlink() {
                    return Err(io::Error::other("Managed install root must be a directory"));
                }
                let target = fs::read_link(&link)?;
                let legacy = destination.join(&entry);
                if target != bin_target && legacy.canonicalize()? != link.canonicalize()? {
                    return Err(io::Error::other(
                        "Executable does not belong to this managed install",
                    ));
                }
            }
        }
        let stage = tempfile::tempdir_in(&tools)?;
        let prefix = stage.path().join("package");
        fs::create_dir(&prefix)?;
        fs::write(prefix.join("package.json"), r#"{"private":true}"#)?;
        let mut command = match manager {
            PackageManager::Npm => {
                let mut cmd = Command::new("npm");
                cmd.args([
                    "install",
                    "--no-global",
                    "--no-audit",
                    "--no-fund",
                    "--prefix",
                ])
                .arg(&prefix);
                cmd
            }
            PackageManager::Bun => {
                let mut cmd = Command::new("bun");
                cmd.arg("add");
                cmd
            }
        };
        command.current_dir(&prefix);
        if ignore_scripts {
            command.arg("--ignore-scripts");
        }
        self.run_package_command(command.arg("--").arg(package))?;
        let installed = prefix.join(&entry);
        if !installed
            .canonicalize()?
            .starts_with(prefix.canonicalize()?)
            || !is_executable(&installed).map_err(io::Error::other)?
        {
            return Err(io::Error::other("Package did not install its executable"));
        }
        let version = verify(&installed)?;
        let release = Path::new("releases").join(self.id().to_string());
        fs::write(
            prefix.join("install.json"),
            serde_json::to_vec(&ManagedInstall {
                client: client.into(),
                binary: binary.into(),
                method_id: self.state.method_id.clone().expect("installation method"),
                replaces_legacy: self.action() == Action::Upgrade
                    && old_release.as_deref().is_none_or(|p| p == Path::new(".")),
            })?,
        )?;
        let staged_root = stage.path().join("client");
        let root = if self.action() == Action::Install {
            &staged_root
        } else {
            &destination
        };
        let releases = root.join("releases");
        if releases.is_symlink() {
            return Err(io::Error::other("Invalid managed releases directory"));
        }
        fs::create_dir_all(&releases)?;
        let manifest = root.join("install.json");
        if !manifest.is_symlink() {
            symlink("current/install.json", &manifest)?;
        } else if fs::read_link(&manifest)? != Path::new("current/install.json") {
            return Err(io::Error::other("Invalid managed install manifest link"));
        }

        // Cancellation and activation have one commit point.
        let guard = super::state_lock(&self.dir)?;
        self.checkpoint()?;
        fs::rename(&prefix, root.join(&release))?;
        let staged_current = stage.path().join("current");
        symlink(&release, &staged_current)?;
        if self.action() == Action::Install {
            fs::rename(staged_current, root.join("current"))?;
            fs::rename(root, &destination)?;
            if let Err(e) = symlink(&bin_target, &link) {
                fs::rename(&destination, root)?;
                return Err(e);
            }
        } else {
            if fs::read_link(&link)? != bin_target {
                // The legacy package stays in place for processes using its files.
                if old_release.is_none() {
                    symlink(".", &current)?;
                }
                let replacement = stage.path().join("bin");
                symlink(&bin_target, &replacement)?;
                fs::rename(replacement, &link)?;
            }
            fs::rename(staged_current, &current)?;
        }
        self.verified_version(version);
        super::save(&self.dir, &mut self.state)?;
        drop(guard);
        // A pre-manifest install kept its package directly under the client root.
        // Retain it through the first switch, just like a versioned previous release.
        let legacy_modules = destination.join("node_modules");
        if old_release
            .as_ref()
            .filter(|p| p.starts_with("releases"))
            .and_then(|p| fs::File::open(destination.join(p).join("install.json")).ok())
            .and_then(|file| serde_json::from_reader::<_, ManagedInstall>(file).ok())
            .is_some_and(|previous| {
                previous.replaces_legacy && previous.client == client && previous.binary == binary
            })
            && !legacy_modules.is_symlink()
            && destination.join(&entry).canonicalize().is_ok_and(|exe| {
                legacy_modules
                    .canonicalize()
                    .is_ok_and(|modules| exe.starts_with(modules))
            })
        {
            fs::remove_dir_all(legacy_modules)?;
        }
        let releases = destination.join("releases");
        for item in releases.read_dir()? {
            let item = item?;
            let relative = Path::new("releases").join(item.file_name());
            if relative != release
                && Some(&relative) != old_release.as_ref()
                && item.file_type()?.is_dir()
                && uuid::Uuid::parse_str(&item.file_name().to_string_lossy()).is_ok()
            {
                fs::remove_dir_all(item.path())?;
            }
        }
        Ok(())
    }

    pub fn install_global_npm_package(&self, package: &str) -> io::Result<()> {
        self.install_global_npm_package_with(Path::new("npm"), package)
    }

    fn install_global_npm_package_with(&self, program: &Path, package: &str) -> io::Result<()> {
        self.installing()?;
        self.run_package_command(
            Command::new(program)
                .args(["install", "--global", "--no-audit", "--no-fund", "--"])
                .arg(package),
        )
    }

    pub fn install_homebrew_formula(&self, formula: &str) -> io::Result<()> {
        self.install_homebrew_formula_with(Path::new("brew"), formula)
    }

    fn install_homebrew_formula_with(&self, program: &Path, formula: &str) -> io::Result<()> {
        self.installing()?;
        self.run_package_command(Command::new(program).args(["install", "--formula", formula]))
    }

    pub fn run_package_command(&self, command: &mut Command) -> io::Result<()> {
        self.installing()?;
        let overrides: Vec<_> = command
            .get_envs()
            .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value.to_owned())))
            .collect();

        command.env_clear();
        for key in [
            "HOME",
            "PATH",
            "USER",
            "LOGNAME",
            "LANG",
            "TMPDIR",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "no_proxy",
            "all_proxy",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
            "NODE_EXTRA_CA_CERTS",
            "NPM_CONFIG_REGISTRY",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        self.run_logged(command.envs(overrides).env("CI", "1").env("NO_COLOR", "1"))
    }

    pub fn run_setup(&self, command: &mut Command) -> io::Result<()> {
        if self.phase() != Phase::SettingUp {
            return Err(io::Error::other("Setup requires the setting_up phase"));
        }
        self.run_logged(command)
    }

    pub fn run_logged(&self, command: &mut Command) -> io::Result<()> {
        self.checkpoint()?;
        crate::clear_session_environment(command);
        command.env_remove(super::WORKER_OPERATION_ID);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(self.log.try_clone()?)
            .stderr(self.log.try_clone()?)
            .process_group(0)
            .spawn()?;
        let result = loop {
            if let Err(error) = self.checkpoint() {
                break Err(error);
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    return Err(io::Error::other(format!(
                        "{} exited with {status}",
                        if self.phase() == Phase::SettingUp {
                            "Setup"
                        } else {
                            "Installer"
                        }
                    )));
                }
                Ok(None) => thread::sleep(Duration::from_millis(100)),
                Err(error) => break Err(error),
            }
        };
        // Keep the group leader unreaped until escalation so its PID cannot be reused.
        let group = rustix::process::Pid::from_child(&child);
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
        thread::sleep(Duration::from_secs(5));
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        child.wait()?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_operations::{Status, cancel, run};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    fn recorder(root: &Path, name: &str, exit: i32) -> std::path::PathBuf {
        let path = root.join(name);
        fs::write(
            &path,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}.args'\nexit {exit}\n",
                path.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    #[test]
    fn only_valid_shell_text_executes_and_temporary_files_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let done = run(home, "client", "key", "script", |op| {
            op.advance(Phase::Installing)?;
            for invalid in [
                &b"#!/bin/sh\n\0"[..],
                b"<html>",
                b"",
                &vec![b'x'; SCRIPT_LIMIT + 1],
            ] {
                assert!(op.execute_script(invalid).is_err());
            }
            for url in ["http://vendor.test/install", "https://other.test/install"] {
                assert!(
                    op.install_script(&ScriptSource {
                        url,
                        allowed_hosts: &["vendor.test"]
                    })
                    .is_err()
                );
            }
            assert!(
                op.execute_script(&b"#!/bin/sh\nprintf '%s' \"$0\" > failed\nexit 1"[..])
                    .is_err()
            );
            op.execute_script(&b"#!/bin/sh\nprintf '%s' \"$0\" > succeeded"[..])?;
            op.advance(Phase::Verifying)
        })
        .unwrap();
        assert_eq!(done.status, Status::Succeeded);
        for marker in ["failed", "succeeded"] {
            let script = fs::read_to_string(home.join(marker)).unwrap();
            assert!(!Path::new(&script).exists());
        }
    }

    #[test]
    fn cancellation_stops_the_install_process_group_and_cleans_up() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let handle = scope.spawn(move || run(home, "client", "key", "script", |op| {
                op.advance(Phase::Installing)?;
                tx.send(op.id()).unwrap();
                op.execute_script(&b"#!/bin/sh\ntrap '' TERM\nsleep 60 &\necho $! > child\necho \"$0\" > script\nwait"[..])
            }).unwrap());
            let id = rx.recv().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !home.join("script").exists() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(10));
            }
            let pid = fs::read_to_string(home.join("child"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let child = crate::ProcessFingerprint::capture(pid).unwrap();
            cancel(home, id).unwrap();
            assert_eq!(handle.join().unwrap().status, Status::Cancelled);
            assert_eq!(child.observe(), crate::process::ProcessObservation::Exited);
            assert!(!Path::new(fs::read_to_string(home.join("script")).unwrap().trim()).exists());
        });
    }

    #[test]
    fn package_commands_strip_session_overrides() {
        let root = tempfile::tempdir().unwrap();
        let state = run(root.path(), "client", "key", "packages", |operation| {
            operation.advance(Phase::Installing)?;
            operation.run_package_command(
                Command::new("/bin/sh")
                    .env("PONTIA_EXTERNAL_API_TOKEN", "parent")
                    .args([
                        "-c",
                        r#"test -z "${PONTIA_EXTERNAL_API_TOKEN+x}" && test "$CI" = 1"#,
                    ]),
            )?;
            operation.advance(Phase::Verifying)
        })
        .unwrap();
        assert_eq!(state.status, Status::Succeeded);
    }

    #[test]
    fn external_package_recipes_pass_literal_arguments_and_propagate_failures() {
        let root = tempfile::tempdir().unwrap();
        let npm = recorder(root.path(), "npm", 0);
        let brew = recorder(root.path(), "brew", 0);
        let state = run(root.path(), "client", "key", "packages", |operation| {
            operation.advance(Phase::Installing)?;
            operation.install_global_npm_package_with(&npm, "@vendor/client")?;
            operation.install_homebrew_formula_with(&brew, "vendor/tap/client")?;
            operation.advance(Phase::Verifying)
        })
        .unwrap();
        assert_eq!(state.status, Status::Succeeded);
        assert_eq!(
            fs::read_to_string(npm.with_extension("args")).unwrap(),
            "install\n--global\n--no-audit\n--no-fund\n--\n@vendor/client\n"
        );
        assert_eq!(
            fs::read_to_string(brew.with_extension("args")).unwrap(),
            "install\n--formula\nvendor/tap/client\n"
        );

        let failing = recorder(root.path(), "failing-npm", 7);
        let state = run(root.path(), "client", "key", "failure", |operation| {
            operation.advance(Phase::Installing)?;
            operation.install_global_npm_package_with(&failing, "@vendor/client")
        })
        .unwrap();
        assert_eq!(state.status, Status::Failed);
        assert!(state.error.unwrap().contains("Installer exited with"));
    }
}
