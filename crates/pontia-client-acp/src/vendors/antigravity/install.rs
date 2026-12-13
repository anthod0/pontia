use crate::install::Installer;
use pontia_runtime::client_operations::ScriptSource;

pub(crate) fn antigravity_latest_url(os: &str, arch: &str, musl: bool) -> Option<String> {
    let platform = match (os, arch, musl) {
        ("macos", "x86_64", _) => "darwin_amd64",
        ("macos", "aarch64", _) => "darwin_arm64",
        ("linux", "x86_64", false) => "linux_amd64",
        ("linux", "aarch64", false) => "linux_arm64",
        ("linux", "x86_64", true) => "linux_amd64_musl",
        ("linux", "aarch64", true) => "linux_arm64_musl",
        _ => return None,
    };
    Some(format!(
        "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{platform}.json"
    ))
}

pub(super) fn installer() -> Installer {
    Installer {
        key: "antigravity",
        binary: "agy",
        target: ".local/bin/agy",
        version_prefix: super::VERSION_PREFIX,
        source: ScriptSource {
            url: "https://antigravity.google/cli/install.sh",
            allowed_hosts: &["antigravity.google"],
        },
        login: "agy",
        headless: "agy",
        docs: "https://antigravity.google/docs/cli-install",
        latest: |_| {
            antigravity_latest_url(
                std::env::consts::OS,
                std::env::consts::ARCH,
                cfg!(target_env = "musl"),
            )
        },
        options: Default::default(),
    }
}
