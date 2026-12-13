use crate::install::Installer;
use crate::install::prerequisite;
use pontia_agent_control::client_contract::install::InstallProvenance;
use pontia_runtime::client_operations::ScriptSource;
use std::{io, path::Path};

pub(super) fn installer() -> Installer {
    Installer {
        key: "kiro",
        binary: "kiro-cli",
        target: ".local/bin/kiro-cli",
        version_prefix: super::VERSION_PREFIX,
        source: ScriptSource {
            url: "https://cli.kiro.dev/install",
            allowed_hosts: &["cli.kiro.dev"],
        },
        login: "kiro-cli login",
        headless: "kiro-cli login --use-device-flow",
        docs: "https://kiro.dev/docs/getting-started/authentication/",
        latest: |_| Some("https://prod.download.cli.kiro.dev/stable/latest/manifest.json".into()),
        options: crate::install::InstallOptions {
            auth_var: Some("KIRO_API_KEY"),
            cask: Some("kiro-cli"),
            native: |real, _| real.starts_with("/Applications/Kiro CLI.app"),
            legacy_cask: |context, path| {
                // Older Kiro casks moved the app out of Caskroom into /Applications.
                path.canonicalize()
                    .is_ok_and(|real| real.starts_with("/Applications/Kiro CLI.app"))
                    && [
                        context.vars.get("HOMEBREW_PREFIX").map(Path::new),
                        Some(Path::new("/opt/homebrew")),
                        Some(Path::new("/usr/local")),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|prefix| prefix.join("Caskroom/kiro-cli/.metadata").is_dir())
            },
            prerequisites: |context, prerequisites| {
                prerequisites.push(prerequisite(context, "unzip", &["unzip"]));
                let checksum = if cfg!(target_os = "macos") {
                    "shasum"
                } else {
                    "sha256sum"
                };
                prerequisites.push(prerequisite(context, checksum, &[checksum]));
            },
            check_install: |provenance| {
                if provenance == InstallProvenance::VendorNative
                    || (cfg!(target_os = "macos")
                        && Path::new("/Applications/Kiro CLI.app").exists())
                {
                    return Err(io::Error::other(
                        "Use kiro-cli update to update the existing Kiro installation",
                    ));
                }
                Ok(())
            },
            ..Default::default()
        },
    }
}
