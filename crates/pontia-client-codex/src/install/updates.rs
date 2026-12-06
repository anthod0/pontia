use super::*;
use pontia_agent_control::client_contract::install::updates::UpgradeCommand;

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
    let recipe = match spec.provenance {
        InstallProvenance::NpmGlobal => UpgradeCommand::Npm {
            package: PACKAGE,
            ignore_scripts: false,
        },
        InstallProvenance::BunGlobal => UpgradeCommand::Bun(PACKAGE),
        InstallProvenance::PnpmGlobal => UpgradeCommand::Pnpm(PACKAGE),
        InstallProvenance::HomebrewCask => UpgradeCommand::Cask(BINARY),
        InstallProvenance::HomebrewFormula => UpgradeCommand::Formula(BINARY),
        InstallProvenance::VendorNative => UpgradeCommand::Native(&["update"]),
        _ => return Err(io::Error::other("Codex installation source changed")),
    };
    let mut command = recipe.command(&binary)?;
    if spec.provenance == InstallProvenance::VendorNative {
        command.env("CODEX_NON_INTERACTIVE", "1");
    }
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
