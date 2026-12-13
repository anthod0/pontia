//! Agent Client installation capabilities registered by client integrations.

mod uninstall;
pub mod updates;
pub use uninstall::{ManagedTool, link_target};

use super::DetectionContext;
use pontia_runtime::client_operations::{InstallOperation, ManagedInstall, writable_directory};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstallProvenance {
    NotInstalled,
    PontiaManaged,
    VendorNative,
    NpmGlobal,
    BunGlobal,
    PnpmGlobal,
    #[serde(rename = "homebrew")]
    HomebrewFormula,
    HomebrewCask,
    ExternalUnmanaged,
}

impl InstallProvenance {
    pub fn detect(
        context: &DetectionContext<'_>,
        path: &Path,
        binary: &str,
        package: Option<&str>,
        vendor: impl FnOnce(&Path, &Path) -> bool,
    ) -> Self {
        let real = match path.canonicalize() {
            Ok(real) => real,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
                return Self::NotInstalled;
            }
            Err(_) => return Self::ExternalUnmanaged,
        };
        if !pontia_runtime::executable::is_executable(&real).unwrap_or(false) {
            return Self::ExternalUnmanaged;
        }
        if real.starts_with("/nix/store") {
            return Self::ExternalUnmanaged;
        }
        let root = context.pontia_home.join("tools").join(binary);
        let manifest = root.join("install.json");
        let entry = Path::new("node_modules/.bin").join(binary);
        let matches = |candidate: &Path| candidate.canonicalize().is_ok_and(|p| p == real);
        if !root.is_symlink()
            && root.canonicalize().is_ok_and(|p| real.starts_with(p))
            && matches(&context.pontia_home.join("tools/bin").join(binary))
        {
            let legacy = matches(&root.join(&entry));
            let managed = fs::File::open(&manifest)
                .ok()
                .and_then(|f| serde_json::from_reader::<_, ManagedInstall>(f).ok())
                .is_some_and(|m| m.binary == binary && m.client == binary)
                && matches(&root.join("current").join(&entry));
            if managed || (legacy && !manifest.exists()) {
                return Self::PontiaManaged;
            }
        }
        let home = context.vars.get("HOME").map(Path::new);
        let brew = context.vars.get("HOMEBREW_PREFIX").map(Path::new);
        for prefix in [
            Some(Path::new("/opt/homebrew")),
            Some(Path::new("/usr/local")),
            Some(Path::new("/home/linuxbrew/.linuxbrew")),
            brew,
        ]
        .into_iter()
        .flatten()
        {
            if real.starts_with(prefix.join("Cellar")) {
                return Self::HomebrewFormula;
            }
            if real.starts_with(prefix.join("Caskroom")) {
                return Self::HomebrewCask;
            }
        }
        if real
            .ancestors()
            .any(|path| path.ends_with("Homebrew/Cellar"))
        {
            return Self::HomebrewFormula;
        }
        if let Some(package) = package {
            let bun = context
                .vars
                .get("BUN_INSTALL")
                .map(std::path::PathBuf::from)
                .or_else(|| home.map(|p| p.join(".bun")));
            if bun.is_some_and(|p| {
                real.starts_with(p.join("install/global/node_modules").join(package))
            }) {
                return Self::BunGlobal;
            }
            let pnpm = context
                .vars
                .get("PNPM_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    home.map(|p| {
                        p.join(if cfg!(target_os = "macos") {
                            "Library/pnpm"
                        } else {
                            ".local/share/pnpm"
                        })
                    })
                });
            if pnpm.is_some_and(|p| real == p.join(binary) || real.starts_with(p.join("global"))) {
                return Self::PnpmGlobal;
            }
            if real
                .ancestors()
                .any(|p| p.ends_with(Path::new("lib/node_modules").join(package)))
            {
                return Self::NpmGlobal;
            }
        }
        if home
            .is_some_and(|home| vendor(&real, &home.canonicalize().unwrap_or_else(|_| home.into())))
        {
            Self::VendorNative
        } else {
            Self::ExternalUnmanaged
        }
    }
}

pub fn managed_writability(context: &DetectionContext<'_>, client: &str) -> PrerequisiteStatus {
    let tools = context.pontia_home.join("tools");
    let satisfied = [
        tools.clone(),
        tools.join(client),
        tools.join(client).join("releases"),
        tools.join("bin"),
    ]
    .iter()
    .all(|path| writable_directory(path));
    PrerequisiteStatus {
        id: "writable".into(),
        label: "Writable managed install directory".into(),
        required: true,
        satisfied,
        detected_detail: Some(tools.display().to_string()),
        missing_hint: (!satisfied).then(|| format!("Write access required in {}", tools.display())),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrerequisiteStatus {
    pub id: String,
    pub label: String,
    pub required: bool,
    pub satisfied: bool,
    pub detected_detail: Option<String>,
    pub missing_hint: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallMethod {
    pub id: String,
    pub label: String,
    pub recommended: bool,
    pub supported_on_platform: bool,
    pub source_summary: String,
    pub target_summary: String,
    pub prerequisites: Vec<PrerequisiteStatus>,
}

impl InstallMethod {
    pub fn ready(&self) -> bool {
        self.supported_on_platform
            && self
                .prerequisites
                .iter()
                .all(|p| !p.required || p.satisfied)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthStatus {
    Configured,
    NotConfigured,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthGuidance {
    pub status: AuthStatus,
    pub login_command: Option<String>,
    pub headless_login_command: Option<String>,
    pub env_vars: Vec<String>,
    pub docs_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallSpec {
    pub provenance: InstallProvenance,
    pub methods: Vec<InstallMethod>,
    pub auth: AuthGuidance,
}

impl InstallSpec {
    pub fn select_method(&self, id: Option<&str>) -> Option<&InstallMethod> {
        self.methods
            .iter()
            .find(|m| id.map_or(m.recommended, |id| m.id == id))
    }
}

pub type ServiceRestart = fn(&DetectionContext<'_>, &InstallOperation) -> io::Result<()>;

pub trait ClientInstaller: Send + Sync {
    fn client_type(&self) -> &'static str;
    fn client_key(&self) -> &'static str;
    /// Inspect the device locally without modifying it or accessing the network.
    fn inspect(&self, context: &DetectionContext<'_>) -> InstallSpec;
    /// Inspect without launching processes. Defer version checks to installation.
    fn inspect_passive(&self, context: &DetectionContext<'_>) -> InstallSpec {
        self.inspect(context)
    }
    fn upgrade_method<'a>(&self, _spec: &'a InstallSpec) -> Result<&'a InstallMethod, String> {
        Err(self.unavailable_reason().into())
    }
    fn service_restart(&self) -> Option<ServiceRestart> {
        None
    }
    fn unavailable_reason(&self) -> &'static str {
        "Update management is unavailable for this client"
    }
    fn latest_url(&self, _context: &DetectionContext<'_>) -> Option<String> {
        None
    }
    fn latest<'a>(
        &self,
        url: &'a str,
        etag: Option<&'a str>,
    ) -> super::ClientOperation<'a, Option<(String, Option<String>)>> {
        Box::pin(updates::latest(url, etag))
    }
    fn install(&self, method_id: &str, operation: &mut InstallOperation) -> io::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, os::unix::fs::PermissionsExt};

    #[test]
    fn classifies_the_resolved_executable_by_its_install_location() {
        let root = tempfile::tempdir().unwrap();
        let vars = HashMap::from([
            ("HOME".into(), root.path().display().to_string()),
            (
                "HOMEBREW_PREFIX".into(),
                root.path().join("brew").display().to_string(),
            ),
            (
                "PNPM_HOME".into(),
                root.path().join("pnpm").display().to_string(),
            ),
        ]);
        let context = DetectionContext {
            vars: &vars,
            pontia_home: root.path(),
        };
        for (relative, expected) in [
            (
                "brew/Cellar/client/2/bin/client",
                InstallProvenance::HomebrewFormula,
            ),
            (
                "brew/Caskroom/client/2/client",
                InstallProvenance::HomebrewCask,
            ),
            (
                ".bun/install/global/node_modules/@vendor/client/bin/client",
                InstallProvenance::BunGlobal,
            ),
            ("pnpm/client", InstallProvenance::PnpmGlobal),
            (
                "lib/node_modules/@vendor/client/bin/client",
                InstallProvenance::NpmGlobal,
            ),
            (
                "project/node_modules/@vendor/client/bin/client",
                InstallProvenance::ExternalUnmanaged,
            ),
        ] {
            let path = root.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "#!/bin/sh").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(
                InstallProvenance::detect(
                    &context,
                    &path,
                    "client",
                    Some("@vendor/client"),
                    |_, _| false
                ),
                expected
            );
        }
    }
}
