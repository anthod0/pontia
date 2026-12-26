use std::{
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, Command},
    sync::{mpsc, oneshot},
    time::timeout,
};

#[cfg(feature = "inference")]
use crate::{AssetManager, engine::Engine};
#[cfg(feature = "inference")]
use std::io::{Read, Write};

#[cfg(feature = "inference")]
const IDLE: Duration = Duration::from_secs(60);
const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
enum Request {
    Query(String),
    Documents(Vec<String>),
    Next,
}

#[derive(Serialize, Deserialize)]
enum Response {
    Query(Vec<f32>),
    Batch {
        vectors: Vec<(usize, Vec<u8>)>,
        more: bool,
    },
}

fn frame(value: &impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= MAX_FRAME, "oversized embedding frame");
    Ok([&(bytes.len() as u32).to_be_bytes()[..], &bytes].concat())
}

#[cfg(feature = "inference")]
fn read_request(input: &mut impl Read) -> Result<Request> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= MAX_FRAME, "oversized embedding frame");
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(feature = "inference")]
pub fn run_worker(home: PathBuf) -> Result<()> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        while let Ok(request) = read_request(&mut input) {
            if sender.send(request).is_err() {
                break;
            }
        }
    });
    let mut engine = None;
    let mut pending = Vec::new();
    let mut output = std::io::stdout().lock();
    while let Ok(request) = receiver.recv_timeout(IDLE) {
        if engine.is_none() {
            let background = matches!(request, Request::Documents(_));
            if background {
                // SAFETY: pid zero selects this worker, with no pointer arguments.
                if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) } != 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
            }
            let cores = std::thread::available_parallelism()?.get();
            let default = if background {
                (cores / 4).clamp(1, 2)
            } else {
                (cores / 2).clamp(1, 4)
            };
            let threads = std::env::var("PONTIA_EMBED_THREADS")
                .ok()
                .map(|v| v.parse::<usize>())
                .transpose()?
                .unwrap_or(default);
            ensure!(
                threads > 0 && threads <= i32::MAX as usize,
                "invalid embedding threads"
            );
            engine = Some(Engine::load(
                AssetManager::new(home.clone())?.verified()?,
                threads,
            )?);
        }
        let engine = engine.as_mut().unwrap();
        let response = match request {
            Request::Query(text) => Response::Query(engine.query(&text)?),
            Request::Documents(_) | Request::Next => {
                if let Request::Documents(text) = request {
                    pending.clear();
                    for (id, content) in text.iter().enumerate() {
                        pending.extend(
                            engine
                                .document(content)?
                                .into_iter()
                                .map(|chunk| (id, chunk)),
                        );
                    }
                }
                let count = pending.len().min(4);
                let (ids, chunks): (Vec<_>, Vec<_>) = pending.drain(..count).unzip();
                let vectors = ids.into_iter().zip(engine.batch(&chunks)?).collect();
                Response::Batch {
                    vectors,
                    more: !pending.is_empty(),
                }
            }
        };
        output.write_all(&frame(&response)?)?;
        output.flush()?;
    }
    Ok(())
}

struct Job<I, T> {
    text: I,
    result: oneshot::Sender<Result<T>>,
}

type Query = Job<String, Vec<f32>>;
type Batch = Vec<Vec<Vec<u8>>>;
type Document = Job<Vec<String>, Batch>;
type Pending = (oneshot::Sender<Result<Batch>>, Batch);

#[derive(Clone)]
pub struct EmbedWorkerSupervisor {
    queries: mpsc::Sender<Query>,
    documents: mpsc::Sender<Document>,
    finished: Arc<tokio::sync::Notify>,
    stop: Arc<tokio::sync::Notify>,
    resident: Arc<AtomicBool>,
}

impl EmbedWorkerSupervisor {
    pub fn new(home: PathBuf, threads: Option<std::num::NonZeroUsize>) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("--embed-worker")
            .env("PONTIA_HOME", home)
            .env_remove("PONTIA_EMBED_THREADS");
        if let Some(n) = threads {
            command.env("PONTIA_EMBED_THREADS", n.to_string());
        }
        Ok(Self::start(command))
    }

    fn start(mut command: Command) -> Self {
        let (queries, query_rx) = mpsc::channel(32);
        let (documents, doc_rx) = mpsc::channel(8);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        let finished = Arc::new(tokio::sync::Notify::new());
        let stop = Arc::new(tokio::sync::Notify::new());
        let resident = Arc::new(AtomicBool::new(false));
        tokio::spawn(supervise(
            command,
            query_rx,
            doc_rx,
            finished.clone(),
            stop.clone(),
            resident.clone(),
        ));
        Self {
            queries,
            documents,
            finished,
            stop,
            resident,
        }
    }

    pub async fn shutdown(&self) {
        self.stop.notify_one();
        self.queries.closed().await;
    }

    pub fn resident(&self) -> bool {
        self.resident.load(Ordering::Relaxed)
    }

    pub async fn query(&self, text: String) -> Result<Vec<f32>> {
        submit(&self.queries, text).await
    }

    pub async fn document(&self, text: String) -> Result<Vec<Vec<u8>>> {
        Ok(self.documents(vec![text]).await?.remove(0))
    }

    pub async fn documents(&self, texts: Vec<String>) -> Result<Batch> {
        ensure!((1..=4).contains(&texts.len()), "invalid document batch");
        submit(&self.documents, texts).await
    }

    pub fn finish_backfill(&self) {
        self.finished.notify_one();
    }
}

async fn submit<I, T>(queue: &mpsc::Sender<Job<I, T>>, text: I) -> Result<T> {
    let (result, rx) = oneshot::channel();
    queue
        .send(Job { text, result })
        .await
        .map_err(|_| anyhow::anyhow!("embedding supervisor stopped"))?;
    rx.await?
}

struct Worker {
    process: Child,
    // Child::wait closes attached stdin even when the wait is cancelled by select!.
    input: ChildStdin,
    resident: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.resident.store(false, Ordering::Relaxed);
    }
}

async fn exchange(worker: &mut Worker, req: Request) -> Result<Response> {
    worker.input.write_all(&frame(&req)?).await?;
    let output = worker.process.stdout.as_mut().context("worker stdout")?;
    let len = output.read_u32().await? as usize;
    ensure!(len <= MAX_FRAME, "oversized embedding frame");
    let mut bytes = vec![0; len];
    output.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn request(
    command: &mut Command,
    child: &mut Option<Worker>,
    req: Request,
    resident: &Arc<AtomicBool>,
) -> Result<Response> {
    if child.is_none() {
        let mut process = command.spawn()?;
        let input = process.stdin.take().context("worker stdin")?;
        resident.store(true, Ordering::Relaxed);
        *child = Some(Worker {
            process,
            input,
            resident: resident.clone(),
        });
    }
    let result = timeout(
        Duration::from_secs(30),
        exchange(child.as_mut().unwrap(), req),
    )
    .await
    .context("embedding timed out")
    .and_then(|v| v);
    if result.is_err()
        && let Some(mut failed) = child.take()
    {
        let _ = failed.process.kill().await;
    }
    result
}

async fn supervise(
    mut command: Command,
    mut queries: mpsc::Receiver<Query>,
    mut documents: mpsc::Receiver<Document>,
    finished: Arc<tokio::sync::Notify>,
    stop: Arc<tokio::sync::Notify>,
    resident: Arc<AtomicBool>,
) {
    let mut child: Option<Worker> = None;
    let run = async {
        let mut pending: Option<Pending> = None;
        let mut background = false;
        let mut short_idle = false;
        loop {
            // A document yields between microbatches. Queries never disturb the worker's cursor.
            let (req, tx, mut chunks) = tokio::select! {
                biased;
                _ = async { child.as_mut().unwrap().process.wait().await }, if child.is_some() => {
                    child = None;
                    pending = None;
                    continue;
                }
                _ = finished.notified() => {
                    short_idle = true;
                    continue;
                }
                _ = tokio::time::sleep(Duration::from_secs(10)), if short_idle && pending.is_none() => {
                    if let Some(mut idle) = child.take() {
                        let _ = idle.process.kill().await;
                    }
                    short_idle = false;
                    continue;
                }
                Some(job) = queries.recv() => {
                    if job.result.is_closed() {
                        continue;
                    }
                    short_idle = false;
                    if child.is_none() {
                        background = false;
                    }
                    let query = Request::Query(job.text);
                    let result = match request(&mut command, &mut child, query, &resident).await {
                        Ok(Response::Query(vector)) => Ok(vector),
                        Ok(_) => Err(anyhow::anyhow!("unexpected query response")),
                        Err(e) => {
                            pending = None;
                            Err(e)
                        }
                    };
                    let _ = job.result.send(result);
                    continue;
                }
                _ = tokio::time::sleep(Duration::from_millis(50)), if pending.is_some() => {
                    let (tx, chunks) = pending.take().unwrap();
                    (Request::Next, tx, chunks)
                }
                job = documents.recv(), if pending.is_none() => {
                    let Some(job) = job else { break };
                    // ORT thread counts and process priority are fixed on first use.
                    if !background && let Some(mut foreground) = child.take() {
                        let _ = foreground.process.kill().await;
                    }
                    background = true;
                    short_idle = false;
                    let chunks = vec![Vec::new(); job.text.len()];
                    (Request::Documents(job.text), job.result, chunks)
                }
            };
            if tx.is_closed() {
                continue;
            }
            let result = match request(&mut command, &mut child, req, &resident).await {
                Ok(Response::Batch { vectors, more })
                    if !vectors.is_empty() && vectors.iter().all(|(id, _)| *id < chunks.len()) =>
                {
                    for (id, vector) in vectors {
                        chunks[id].push(vector);
                    }
                    if more {
                        pending = Some((tx, chunks));
                        continue;
                    }
                    if chunks.iter().any(Vec::is_empty) {
                        Err(anyhow::anyhow!("missing document embedding"))
                    } else {
                        Ok(chunks)
                    }
                }
                Ok(_) => Err(anyhow::anyhow!("unexpected document response")),
                Err(e) => Err(e),
            };
            let _ = tx.send(result);
        }
    };
    tokio::select! { _ = stop.notified() => {}, _ = run => {} }
    if let Some(mut worker) = child {
        let _ = worker.process.kill().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lazy_spawn_query_priority_and_recovery_after_sigkill() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("requests");
        let mut command = Command::new("python3");
        command.current_dir(dir.path()).arg("-c").arg(
            r#"
import json, os, signal, struct, sys
with open("requests", "a") as log:
    while header := sys.stdin.buffer.read(4):
        request = json.loads(sys.stdin.buffer.read(struct.unpack(">I", header)[0]))
        if request == {"Query": "crash"}:
            os.kill(os.getpid(), signal.SIGKILL)
        if request == "Next":
            reply = {"Batch": {"vectors": [[0,[2]]], "more": False}}
        elif request.get("Documents") == ["a", "b"]:
            reply = {"Batch": {"vectors": [[0,[1]],[0,[2]],[1,[3]]], "more": False}}
        elif "Documents" in request:
            reply = {"Batch": {"vectors": [[0,[1]]], "more": True}}
        else:
            reply = {"Query": [3.0]}
        with open("pid","w") as pid:
            print(os.getpid(),file=pid)
        print(request if request == "Next" else next(iter(request)), file=log, flush=True)
        body = json.dumps(reply).encode()
        sys.stdout.buffer.write(struct.pack(">I", len(body)) + body)
        sys.stdout.buffer.flush()
"#,
        );
        let supervisor = EmbedWorkerSupervisor::start(command);
        assert!(!log.exists());
        assert!(supervisor.query("crash".into()).await.is_err());
        let (doc, query) =
            tokio::join!(biased; supervisor.document("text".into()),supervisor.query("ask".into()));
        assert_eq!(query?, vec![3.]);
        assert_eq!(doc?, vec![vec![1], vec![2]]);
        assert_eq!(std::fs::read_to_string(log)?, "Query\nDocuments\nNext\n");
        assert_eq!(
            supervisor.documents(vec!["a".into(), "b".into()]).await?,
            vec![vec![vec![1], vec![2]], vec![vec![3]]]
        );
        let pid = std::fs::read_to_string(dir.path().join("pid"))?;
        let alive = || {
            std::process::Command::new("kill")
                .args(["-0", pid.trim()])
                .output()
                .unwrap()
                .status
                .success()
        };
        tokio::time::pause();
        supervisor.finish_backfill();
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(9)).await;
        assert!(alive());
        tokio::time::advance(Duration::from_secs(2)).await;
        tokio::time::resume();
        timeout(Duration::from_secs(2), async {
            while alive() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        supervisor.query("again".into()).await?;
        assert!(supervisor.resident());
        supervisor.shutdown().await;
        assert!(!supervisor.resident());
        assert!(supervisor.query("stopped".into()).await.is_err());
        Ok(())
    }
}
