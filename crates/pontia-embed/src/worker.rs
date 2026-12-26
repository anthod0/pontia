use std::{
    io::{Read, Write},
    path::PathBuf,
    process::Stdio,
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

use crate::{AssetManager, engine::Engine};

const IDLE: Duration = Duration::from_secs(60);
const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
enum Request {
    Query(String),
    Document(String),
    Next,
}

#[derive(Serialize, Deserialize)]
enum Response {
    Query(Vec<f32>),
    Batch { vectors: Vec<Vec<u8>>, more: bool },
}

fn frame(value: &impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= MAX_FRAME, "oversized embedding frame");
    Ok([&(bytes.len() as u32).to_be_bytes()[..], &bytes].concat())
}

fn read_request(input: &mut impl Read) -> Result<Request> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= MAX_FRAME, "oversized embedding frame");
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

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
            let background = matches!(request, Request::Document(_));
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
            Request::Document(_) | Request::Next => {
                if let Request::Document(text) = request {
                    pending = engine.document(&text)?;
                }
                let count = pending.len().min(4);
                let vectors = engine.batch(&pending[..count])?;
                pending.drain(..count);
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

struct Job<T> {
    text: String,
    result: oneshot::Sender<Result<T>>,
}

type Query = Job<Vec<f32>>;
type Document = Job<Vec<Vec<u8>>>;
type Pending = (oneshot::Sender<Result<Vec<Vec<u8>>>>, Vec<Vec<u8>>);

#[derive(Clone)]
pub struct EmbedWorkerSupervisor {
    queries: mpsc::Sender<Query>,
    documents: mpsc::Sender<Document>,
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
        tokio::spawn(supervise(command, query_rx, doc_rx));
        Self { queries, documents }
    }

    pub async fn query(&self, text: String) -> Result<Vec<f32>> {
        submit(&self.queries, text).await
    }

    pub async fn document(&self, text: String) -> Result<Vec<Vec<u8>>> {
        submit(&self.documents, text).await
    }
}

async fn submit<T>(queue: &mpsc::Sender<Job<T>>, text: String) -> Result<T> {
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
) -> Result<Response> {
    if child.is_none() {
        let mut process = command.spawn()?;
        let input = process.stdin.take().context("worker stdin")?;
        *child = Some(Worker { process, input });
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
) {
    let mut child: Option<Worker> = None;
    let mut pending: Option<Pending> = None;
    loop {
        // A document yields between microbatches. Queries never disturb the worker's cursor.
        let (req, tx, mut chunks) = tokio::select! {
            biased;
            _ = async { child.as_mut().unwrap().process.wait().await }, if child.is_some() => {
                child = None;
                pending = None;
                continue;
            }
            Some(job) = queries.recv() => {
                if job.result.is_closed() {
                    continue;
                }
                let query = Request::Query(job.text);
                let result = match request(&mut command, &mut child, query).await {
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
                (Request::Document(job.text), job.result, Vec::new())
            }
        };
        if tx.is_closed() {
            continue;
        }
        let result = match request(&mut command, &mut child, req).await {
            Ok(Response::Batch { vectors, more }) => {
                chunks.extend(vectors);
                if more {
                    pending = Some((tx, chunks));
                    continue;
                }
                Ok(chunks)
            }
            Ok(_) => Err(anyhow::anyhow!("unexpected document response")),
            Err(e) => Err(e),
        };
        let _ = tx.send(result);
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
            reply = {"Batch": {"vectors": [[2]], "more": False}}
        elif "Document" in request:
            reply = {"Batch": {"vectors": [[1]], "more": True}}
        else:
            reply = {"Query": [3.0]}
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
        assert_eq!(std::fs::read_to_string(log)?, "Query\nDocument\nNext\n");
        Ok(())
    }
}
