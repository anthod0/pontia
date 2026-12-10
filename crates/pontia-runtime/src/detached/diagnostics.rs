use std::{
    collections::VecDeque,
    fs::File,
    io::{self, PipeReader, PipeWriter, Read, Write},
    path::Path,
    process::{Child, Command, ExitStatus},
    sync::Mutex,
    thread::JoinHandle,
};

use rustix::event::{PollFd, PollFlags, poll};

use crate::ProcessFingerprint;

use super::{detached_command, reap_detached_child, reap_with};

const STDERR_TAIL_BYTES: usize = 8192;
const RECENT_EXITS: usize = 256;
static EXITS: Mutex<VecDeque<(ProcessFingerprint, ProcessExit)>> = Mutex::new(VecDeque::new());

#[derive(Clone, Debug)]
pub struct ProcessExit {
    /// PID of the direct child whose status was collected.
    pub pid: u32,
    pub status: ExitStatus,
    pub stderr_tail: Vec<u8>,
}

/// Recent exits observed by this daemon, keyed by the direct child or its verified
/// service fingerprint supplied to `reap_for`.
/// Returns None until the reaper publishes the exit or after it has been evicted.
pub fn process_exit(process: &ProcessFingerprint) -> Option<ProcessExit> {
    EXITS
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(id, _)| id == process)
        .map(|(_, exit)| exit.clone())
}

pub struct DiagnosedChild {
    child: Child,
    pub fingerprint: Option<ProcessFingerprint>,
    finished: PipeWriter,
    reader: JoinHandle<Vec<u8>>,
}

impl DiagnosedChild {
    /// Spawn with a private stderr stream, keeping the existing log alive across daemon restarts.
    pub fn spawn(mut command: Command, log: File) -> io::Result<Self> {
        let (stderr, writer) = io::pipe()?;
        let (finished_reader, finished) = io::pipe()?;
        let (guard, ownership) = io::pipe()?;
        // cat waits for the daemon's guard to close, then takes over the same stderr
        // pipe. Surviving writers retain a reader when pontiad shuts down abruptly.
        let fallback = detached_command(Path::new("/bin/cat"), "Pontia process log")?
            .args(["-", "/dev/fd/2"])
            .stdin(guard)
            .stderr(stderr.try_clone()?)
            .stdout(log.try_clone()?)
            .spawn()?;
        reap_detached_child(fallback);
        let reader = std::thread::Builder::new().spawn(move || {
            let _ownership = ownership;
            let mut tail = VecDeque::with_capacity(STDERR_TAIL_BYTES);
            // Keep bytes already read even if the stream itself fails.
            let _ = read_stderr(stderr, finished_reader, log, &mut tail);
            tail.into()
        })?;
        let child = command.stderr(writer).spawn()?;
        let fingerprint = ProcessFingerprint::capture_unreaped(&child);
        Ok(Self {
            child,
            fingerprint,
            finished,
            reader,
        })
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub fn kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }

    pub fn reap(self) {
        let key = self.fingerprint.clone();
        self.reap_with_key(key);
    }

    /// Associate the launcher's exit with a verified service process in its tree.
    pub fn reap_for(self, service: ProcessFingerprint) {
        self.reap_with_key(Some(service));
    }

    fn reap_with_key(self, key: Option<ProcessFingerprint>) {
        let pid = self.id();
        reap_with(self.child, move |status| {
            drop(self.finished);
            if let (Ok(status), Some(key)) = (status, key) {
                let exit = ProcessExit::collect(pid, status, self.reader);
                let mut exits = EXITS.lock().unwrap();
                if exits.len() == RECENT_EXITS {
                    exits.pop_front();
                }
                exits.push_back((key, exit));
            }
        });
    }

    pub fn wait(mut self) -> io::Result<ProcessExit> {
        let status = self.child.wait()?;
        drop(self.finished);
        Ok(ProcessExit::collect(self.child.id(), status, self.reader))
    }
}

fn read_stderr(
    mut stderr: PipeReader,
    finished: PipeReader,
    mut log: File,
    tail: &mut VecDeque<u8>,
) -> io::Result<()> {
    let mut buffer = [0; STDERR_TAIL_BYTES];
    let mut capture = |chunk: &[u8]| {
        // A failed log write must not block the child or hide its crash diagnostics.
        let _ = log.write_all(chunk);
        tail.drain(..(tail.len() + chunk.len()).saturating_sub(STDERR_TAIL_BYTES));
        tail.extend(chunk);
    };
    loop {
        let mut fds = [
            PollFd::new(&stderr, PollFlags::IN),
            PollFd::new(&finished, PollFlags::IN),
        ];
        match poll(&mut fds, None) {
            Err(rustix::io::Errno::INTR) => continue,
            result => {
                result?;
            }
        }
        if !fds[1].revents().is_empty() {
            // Only bytes already queued belong to this snapshot. Descendants
            // can retain the descriptor, so waiting for EOF could hang forever.
            let pending = rustix::io::ioctl_fionread(&stderr)?;
            let mut remaining = stderr.take(pending);
            loop {
                let size = remaining.read(&mut buffer)?;
                if size == 0 {
                    break;
                }
                capture(&buffer[..size]);
            }
            break;
        }
        let size = stderr.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        capture(&buffer[..size]);
    }
    Ok(())
}

impl ProcessExit {
    fn collect(pid: u32, status: ExitStatus, reader: JoinHandle<Vec<u8>>) -> Self {
        Self {
            pid,
            status,
            stderr_tail: reader.join().expect("stderr reader panicked"),
        }
    }
}
