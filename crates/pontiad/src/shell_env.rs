use std::{
    collections::BTreeMap,
    env,
    ffi::{CStr, OsStr, OsString},
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

type Environment = BTreeMap<String, String>;

pub(crate) fn probe() -> Environment {
    let managed = env::var_os("INVOCATION_ID").is_some_and(|id| !id.is_empty())
        || env::var_os("XPC_SERVICE_NAME").is_some_and(|id| !id.is_empty() && id != "0");
    if !enabled(env::var("PONTIA_SHELL_ENV").ok().as_deref(), managed) {
        return Environment::new();
    }
    let shell = env::var_os("SHELL").filter(|s| !s.is_empty());
    if let Ok(exe) = env::current_exe()
        && let Some(delta) = probe_shell(
            shell.as_deref(),
            &exe,
            [Duration::from_secs(5), Duration::from_secs(3)],
        )
    {
        return delta;
    }
    eprintln!("pontiad: shell environment probe failed, continuing with service environment");
    Environment::new()
}

fn enabled(mode: Option<&str>, managed: bool) -> bool {
    match mode {
        None | Some("auto") => managed,
        Some("always") => true,
        _ => false,
    }
}

// Resolve the account inside the timed child, since NSS may contact a directory service.
pub(crate) fn exec_account_shell() -> io::Result<()> {
    let shell = account_shell().ok_or_else(|| io::Error::other("account shell unavailable"))?;
    Err(pontia_runtime::child_command(shell)
        .args(env::args_os().skip(2))
        .exec())
}

fn account_shell() -> Option<OsString> {
    let mut buffer = vec![0u8; 1024];
    loop {
        let mut entry = std::mem::MaybeUninit::uninit();
        let mut found = std::ptr::null_mut();
        // SAFETY: getpwuid_r writes into the supplied record and buffer. The
        // shell string is copied before either goes out of scope.
        unsafe {
            let status = libc::getpwuid_r(
                libc::getuid(),
                entry.as_mut_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut found,
            );
            if status == libc::ERANGE {
                buffer.resize(buffer.len() * 2, 0);
                continue;
            }
            if status != 0 || found.is_null() || (*found).pw_shell.is_null() {
                return None;
            }
            return Some(
                OsStr::from_bytes(CStr::from_ptr((*found).pw_shell).to_bytes()).to_owned(),
            );
        }
    }
}

fn probe_shell(shell: Option<&OsStr>, exe: &Path, timeouts: [Duration; 2]) -> Option<Environment> {
    [true, false]
        .into_iter()
        .zip(timeouts)
        .find_map(|(interactive, timeout)| attempt(shell, exe, interactive, timeout))
}

fn attempt(
    shell: Option<&OsStr>,
    exe: &Path,
    interactive: bool,
    timeout: Duration,
) -> Option<Environment> {
    use std::os::{fd::OwnedFd, unix::net::UnixStream};
    let marker = uuid::Uuid::now_v7().simple().to_string();
    let (mut reader, writer) = UnixStream::pair().ok()?;
    reader.set_nonblocking(true).ok()?;
    let mut command = pontia_runtime::child_command(shell.unwrap_or(exe.as_os_str()));
    if shell.is_none() {
        command.arg("--exec-account-shell");
    }
    command.arg("-l");
    if interactive {
        command.arg("-i");
    }
    // An interactive probe must not try to take control of the caller's terminal.
    // SAFETY: setsid is async-signal-safe and only affects the child.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command
        .args([
            "-c",
            &format!(r#""$PONTIA_PROBE_EXE" --print-env {marker}"#),
        ])
        .env("PONTIA_PROBE_EXE", exe)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    while Instant::now() < deadline && bytes.len() <= 8 * 1024 * 1024 {
        let Ok(status) = child.try_wait() else { break };
        match reader.read(&mut chunk) {
            Ok(n) if n > 0 => {
                bytes.extend_from_slice(&chunk[..n]);
                continue;
            }
            Err(err) if err.kind() != io::ErrorKind::WouldBlock => break,
            _ => {}
        }
        if let Some(status) = status {
            if status.success()
                && let Some(delta) = parse(&bytes, &marker, |key| env::var_os(key))
            {
                return Some(delta);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: a negative child PID addresses the dedicated probe process group.
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    let _ = child.wait();
    None
}

pub(crate) fn print(marker: &str) -> io::Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    write!(output, "\0{marker}\0")?;
    for (key, mut value) in env::vars_os() {
        if key == "PATH" {
            value = merged_path(&value, None);
        }
        output.write_all(key.as_bytes())?;
        output.write_all(b"=")?;
        output.write_all(value.as_bytes())?;
        output.write_all(b"\0")?;
    }
    write!(output, "{marker}\0")?;
    output.flush()
}

fn merged_path(probed: &OsStr, service: Option<&OsStr>) -> OsString {
    let mut paths = Vec::new();
    for mut path in env::split_paths(probed).chain(service.into_iter().flat_map(env::split_paths)) {
        if path.iter().any(|part| part == "fnm_multishells") {
            let Ok(real) = path.canonicalize() else {
                continue;
            };
            path = real;
        }
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    env::join_paths(paths).unwrap_or_else(|_| probed.to_owned())
}

fn parse(
    bytes: &[u8],
    marker: &str,
    existing: impl Fn(&str) -> Option<OsString>,
) -> Option<Environment> {
    let mut fields = bytes.split(|b| *b == 0);
    fields.find(|field| *field == marker.as_bytes())?;
    let mut delta = Environment::new();
    for field in fields {
        if field == marker.as_bytes() {
            return Some(delta);
        }
        let Ok(field) = std::str::from_utf8(field) else {
            continue;
        };
        let (key, value) = field.split_once('=')?;
        if key == "PATH" {
            let service = existing(key);
            let path = merged_path(value.as_ref(), service.as_deref());
            delta.insert(key.into(), path.into_string().ok()?);
        } else if import_key(key) && existing(key).is_none() {
            delta.insert(key.into(), value.into());
        }
    }
    None
}

fn import_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .enumerate()
            .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
        && !["PONTIA_", "__MISE_", "TMUX_", "BASH_FUNC_", "TERM_PROGRAM"]
            .iter()
            .any(|p| key.starts_with(p))
        && !matches!(
            key,
            "_" | "SHLVL"
                | "COLORTERM"
                | "SSH_TTY"
                | "WINDOWID"
                | "PPID"
                | "SHELLOPTS"
                | "BASHOPTS"
                | "PWD"
                | "OLDPWD"
                | "TERM"
                | "TMUX"
                | "FNM_MULTISHELL_PATH"
                | "SHELL_SESSION_ID"
                | "TTY"
                | "COLUMNS"
                | "LINES"
        )
}

#[cfg(test)]
mod tests;
