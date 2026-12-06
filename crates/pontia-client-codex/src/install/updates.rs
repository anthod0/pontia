use super::*;
use pontia_core::Error;
use reqwest::header::{ETAG, IF_NONE_MATCH};
use std::{process::Command, time::Duration};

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
                "Codex version response exceeds 256 KiB".into(),
            ));
        }
        body.extend_from_slice(&bytes);
    }
    #[derive(serde::Deserialize)]
    struct Release {
        version: String,
    }
    let Release { version } = serde_json::from_slice(&body)?;
    semver::Version::parse(&version).map_err(io::Error::other)?;
    let tag = response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    Ok(Some((version, tag)))
}

pub(super) fn external_method(
    source: InstallProvenance,
    context: &DetectionContext<'_>,
) -> Option<InstallMethod> {
    use InstallProvenance::*;
    let (id, program) = match source {
        NpmGlobal => ("npm_global", "npm"),
        BunGlobal => ("bun_global", "bun"),
        PnpmGlobal => ("pnpm_global", "pnpm"),
        HomebrewFormula | HomebrewCask => ("homebrew", "brew"),
        VendorNative => ("vendor_native", "codex"),
        _ => return None,
    };
    let binary = crate::setup::find_executable(context.search_path())
        .ok()
        .flatten()?;
    let mut prerequisites = Vec::new();
    if source != VendorNative {
        prerequisites.push(prerequisite(context, program));
    }
    if matches!(source, NpmGlobal | BunGlobal | PnpmGlobal) {
        let real = binary.canonicalize().ok()?;
        let directory = real
            .ancestors()
            .find(|p| p.ends_with("node_modules"))
            .or(real.parent())?;
        let writable = pontia_runtime::client_operations::writable_directory(directory)
            && binary
                .parent()
                .is_some_and(pontia_runtime::client_operations::writable_directory);
        prerequisites.push(PrerequisiteStatus {
            id: "writable".into(),
            label: "Writable global installation".into(),
            required: true,
            satisfied: writable,
            detected_detail: Some(directory.display().to_string()),
            missing_hint: (!writable)
                .then(|| "Write access to the global installation is required".into()),
        });
    }
    Some(InstallMethod {
        id: id.into(),
        label: format!("Upgrade with {program}"),
        supported_on_platform: true,
        recommended: true,
        source_summary: program.into(),
        target_summary: binary.display().to_string(),
        prerequisites,
    })
}

pub(super) fn upgrade_external(
    installer: &CodexInstaller,
    id: &str,
    op: &mut InstallOperation,
) -> io::Result<()> {
    let vars = std::env::vars().collect();
    let context = DetectionContext {
        vars: &vars,
        pontia_home: op.pontia_home(),
    };
    let spec = installer.inspect(&context);
    let method = installer.upgrade_method(&spec).map_err(io::Error::other)?;
    if method.id != id {
        return Err(io::Error::other("Codex installation source changed"));
    }
    let binary =
        crate::setup::resolve_executable(context.search_path()).map_err(io::Error::other)?;
    let path = vars.get("PATH").map(String::as_str).unwrap_or_default();
    op.set_from_version(cli_version(&binary, path, "codex-cli "));
    op.advance(Phase::Upgrading)?;
    let mut command = match spec.provenance {
        InstallProvenance::NpmGlobal => {
            let real = binary.canonicalize()?;
            let prefix = real
                .ancestors()
                .find(|p| p.ends_with("lib/node_modules"))
                .and_then(Path::parent)
                .and_then(Path::parent)
                .ok_or_else(|| io::Error::other("Cannot locate Codex npm prefix"))?;
            let mut cmd = Command::new("npm");
            cmd.env("npm_config_prefix", prefix).args([
                "install",
                "--global",
                "@openai/codex@latest",
            ]);
            cmd
        }
        InstallProvenance::BunGlobal | InstallProvenance::PnpmGlobal => {
            let mut cmd = Command::new(if spec.provenance == InstallProvenance::BunGlobal {
                "bun"
            } else {
                "pnpm"
            });
            cmd.args(["add", "--global", "@openai/codex@latest"]);
            cmd
        }
        InstallProvenance::HomebrewCask | InstallProvenance::HomebrewFormula => {
            let mut cmd = Command::new("brew");
            let kind = if spec.provenance == InstallProvenance::HomebrewCask {
                "--cask"
            } else {
                "--formula"
            };
            cmd.args(["upgrade", kind, "codex"]);
            cmd
        }
        InstallProvenance::VendorNative => {
            let mut cmd = Command::new(&binary);
            cmd.arg("update").env("CODEX_NON_INTERACTIVE", "1");
            cmd
        }
        _ => return Err(io::Error::other("Codex installation source changed")),
    };
    for key in ["PNPM_HOME", "BUN_INSTALL", "HOMEBREW_PREFIX", "CODEX_HOME"] {
        if let Some(value) = vars.get(key) {
            command.env(key, value);
        }
    }
    op.run_package_command(&mut command)?;
    op.advance(Phase::Verifying)?;
    op.verified_version(
        cli_version(&binary, path, "codex-cli ")
            .ok_or_else(|| io::Error::other("Upgraded Codex did not report a version"))?,
    );
    Ok(())
}
