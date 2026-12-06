use crate::AcpLaunch;
use pontia_core::{Error, Result};
use std::path::Path;

pub(crate) fn resolve_command(config: &AcpLaunch, cwd: &Path) -> Result<AcpLaunch> {
    let command = Path::new(&config.command);
    let candidates = if command.is_absolute() {
        vec![command.to_path_buf()]
    } else if command.components().count() > 1 {
        vec![cwd.join(command)]
    } else {
        let directories = match config.env.get("PATH") {
            Some(path) => std::env::split_paths(path).collect(),
            None => pontia_runtime::executable::inherited_search_path(None),
        };
        directories
            .into_iter()
            .map(|entry| cwd.join(entry).join(command))
            .collect()
    };
    let executable = candidates
        .into_iter()
        .find(|candidate| {
            if !candidate.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                candidate
                    .metadata()
                    .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
            }
            #[cfg(not(unix))]
            {
                true
            }
        })
        .ok_or_else(|| Error::Domain(format!("ACP executable not found: {}", config.command)))?;
    let mut resolved = config.clone();
    // Preserve executable symlinks: virtual environments and multicall binaries
    // can derive their behavior from the invocation path.
    resolved.command = executable
        .to_str()
        .ok_or_else(|| Error::Domain("ACP executable path is not UTF-8".into()))?
        .into();
    Ok(resolved)
}

pub(crate) fn start_command(config: &AcpLaunch) -> String {
    // A diagnostic rendering, never executed through a shell.
    std::iter::once(&config.command)
        .chain(config.args.iter())
        .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}
