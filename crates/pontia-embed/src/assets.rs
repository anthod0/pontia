use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey, pkcs8::DecodePublicKey};
use reqwest::{
    Client, StatusCode,
    header::{CONTENT_RANGE, RANGE},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const MODEL: &str = "embeddinggemma-300m-q4";
const FILES: [&str; 5] = [
    "model_q4.onnx",
    "model_q4.onnx_data",
    "tokenizer.json",
    "GEMMA_TERMS_OF_USE.txt",
    "NOTICE",
];
const TARGET: &str = env!("EMBED_TARGET");
const API: u32 = ort::MINOR_VERSION;
const LIB: &str = if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};
const LIMIT: u64 = 1024 * 1024;
const RESERVE: u64 = 600 * 1024 * 1024;

#[derive(Deserialize)]
struct Envelope {
    manifest: String,
    signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    schema_version: u32,
    model: String,
    ort_api_version: u32,
    artifacts: HashMap<String, Artifact>,
}

#[derive(Clone, Deserialize)]
struct Artifact {
    url: String,
    sha256: String,
    size: u64,
}

pub(crate) struct Assets {
    pub model: PathBuf,
    pub library: PathBuf,
}

pub struct AssetManager {
    home: PathBuf,
    key: VerifyingKey,
    origin: String,
}

impl AssetManager {
    pub fn new(home: PathBuf) -> Result<Self> {
        let pem =
            option_env!("RELEASE_PUBLIC_KEY").context("build has no release verification key")?;
        Ok(Self {
            home,
            key: VerifyingKey::from_public_key_pem(pem.trim())?,
            origin: format!("https://get.pontia.dev/semantic/{API}"),
        })
    }

    fn manifest(&self, bytes: &[u8]) -> Result<Manifest> {
        ensure!(bytes.len() <= LIMIT as usize, "oversized manifest");
        let envelope: Envelope = serde_json::from_slice(bytes)?;
        let payload = STANDARD.decode(envelope.manifest)?;
        let sig = Signature::from_slice(&STANDARD.decode(envelope.signature)?)?;
        self.key
            .verify_strict(&payload, &sig)
            .context("invalid embedding signature")?;
        let manifest: Manifest = serde_json::from_slice(&payload)?;
        ensure!(
            manifest.schema_version == 1
                && manifest.model == MODEL
                && manifest.ort_api_version == API,
            "incompatible embedding assets"
        );
        Ok(manifest)
    }

    fn plan<'a>(
        &self,
        manifest: &'a Manifest,
        create: bool,
    ) -> Result<(Assets, Vec<(PathBuf, &'a Artifact)>)> {
        let mut files = Vec::new();
        let mut group = |prefix: &str, names: &[&str], base: &str| -> Result<PathBuf> {
            let mut hash = Sha256::new();
            let mut entries = Vec::new();
            for name in names {
                let id = format!("{prefix}/{name}");
                let file = manifest
                    .artifacts
                    .get(&id)
                    .context("missing embedding artifact")?;
                ensure!(
                    file.url == format!("{}/{id}", self.origin)
                        && (1..=512 * LIMIT).contains(&file.size),
                    "invalid embedding artifact"
                );
                hash.update(file.sha256.as_bytes());
                entries.push((name, file));
            }
            let dir = directory(&self.home, &format!("{base}/{:x}", hash.finalize()), create)?;
            files.extend(
                entries
                    .into_iter()
                    .map(|(name, file)| (dir.join(name), file)),
            );
            Ok(dir)
        };
        let model = group(MODEL, &FILES, &format!("models/{MODEL}"))?;
        let library = group(TARGET, &[LIB], &format!("runtime/onnxruntime/{API}"))?.join(LIB);
        Ok((Assets { model, library }, files))
    }

    pub(crate) fn verified(&self) -> Result<Assets> {
        let dir = directory(&self.home, &format!("models/{MODEL}"), false)?;
        let mut bytes = Vec::new();
        open(&dir.join("manifest.json"), false)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        let manifest = self.manifest(&bytes)?;
        let (assets, files) = self.plan(&manifest, false)?;
        for (path, file) in files {
            verify(&path, file)?;
        }
        Ok(assets)
    }

    /// Only called after explicit opt-in. The local manifest commits both generations together.
    pub async fn install(&self) -> Result<()> {
        let dir = directory(&self.home, &format!("models/{MODEL}"), true)?;
        let lock = open(&dir.join("install.lock"), true)?;
        lock.try_lock()?;
        let client = Client::builder()
            .read_timeout(Duration::from_secs(30))
            .build()?;
        let mut response = client
            .get(format!("{}/manifest.json", self.origin))
            .send()
            .await?
            .error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= LIMIT as usize,
                "oversized manifest"
            );
            bytes.extend(chunk);
        }
        let manifest = self.manifest(&bytes)?;
        let (_, files) = self.plan(&manifest, true)?;
        for (path, file) in files {
            if path.try_exists()? && valid_file(&path, file).await? {
                continue;
            }
            download(&client, &path, file).await?;
        }
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        temp.write_all(&bytes)?;
        temp.persist(dir.join("manifest.json"))?;
        Ok(())
    }
}

// Only fixed path components and locally computed hex digests enter the filesystem.
fn directory(home: &Path, relative: &str, create: bool) -> Result<PathBuf> {
    let mut path = home.to_owned();
    for name in relative.split('/') {
        path.push(name);
        if create
            && let Err(e) = fs::create_dir(&path)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        ensure!(path.symlink_metadata()?.is_dir(), "unsafe asset directory");
    }
    Ok(path)
}

fn open(path: &Path, writable: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .append(writable)
        .create(writable)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.nlink() == 1, "unsafe asset file");
    Ok(file)
}

fn checksum(path: &Path, size: u64) -> Result<String> {
    let mut file = open(path, false)?;
    ensure!(file.metadata()?.len() == size, "wrong asset size");
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn verify(path: &Path, file: &Artifact) -> Result<()> {
    ensure!(
        checksum(path, file.size)? == file.sha256,
        "embedding SHA-256 mismatch"
    );
    Ok(())
}

async fn valid_file(path: &Path, file: &Artifact) -> Result<bool> {
    let path = path.to_owned();
    let file = file.clone();
    Ok(tokio::task::spawn_blocking(move || verify(&path, &file).is_ok()).await?)
}

async fn download(client: &Client, path: &Path, file: &Artifact) -> Result<()> {
    let part = path.with_added_extension("part");
    let output = open(&part, true)?;
    let mut offset = output.metadata()?.len();
    if offset > file.size {
        output.set_len(0)?;
        offset = 0;
    }
    let mut output = tokio::fs::File::from_std(output);
    if offset < file.size {
        let available = fs2::available_space(&part)?;
        ensure!(
            available >= RESERVE + file.size - offset,
            "insufficient disk space for embedding assets"
        );
        let mut request = client.get(&file.url);
        if offset > 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
        }
        let mut response = request.send().await?.error_for_status()?;
        if response.status() == StatusCode::OK {
            ensure!(
                available + offset >= RESERVE + file.size,
                "insufficient disk space for full download"
            );
            output.set_len(0).await?;
            offset = 0;
        } else {
            let range = format!("bytes {offset}-{}/{}", file.size - 1, file.size);
            ensure!(
                response.status() == StatusCode::PARTIAL_CONTENT
                    && response
                        .headers()
                        .get(CONTENT_RANGE)
                        .is_some_and(|v| v == range.as_str()),
                "invalid asset range"
            );
        }
        while let Some(chunk) = response.chunk().await? {
            offset += chunk.len() as u64;
            ensure!(offset <= file.size, "oversized asset");
            output.write_all(&chunk).await?;
        }
        output.flush().await?;
        ensure!(offset == file.size, "incomplete asset");
    }
    if !valid_file(&part, file).await? {
        output.set_len(0).await?;
        anyhow::bail!("embedding SHA-256 mismatch");
    }
    fs::rename(part, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        os::unix::fs::symlink,
    };

    #[tokio::test]
    async fn signed_install_resumes_and_rejects_local_tampering() -> Result<()> {
        let home = tempfile::tempdir()?;
        let server = TcpListener::bind("127.0.0.1:0")?;
        let key = SigningKey::from_bytes(&[7; 32]);
        let manager = AssetManager {
            home: home.path().into(),
            key: key.verifying_key(),
            origin: format!("http://{}", server.local_addr()?),
        };
        let mut artifacts = HashMap::new();
        for name in FILES
            .map(|name| format!("{MODEL}/{name}"))
            .into_iter()
            .chain([format!("{TARGET}/{LIB}")])
        {
            let artifact = json!({
                "url": format!("{}/{name}", manager.origin),
                "size": 4,
                "sha256": format!("{:x}", Sha256::digest(b"data"))
            });
            artifacts.insert(name, artifact);
        }
        let payload = serde_json::to_vec(
            &json!({"schema_version":1,"ort_api_version":API,"model":MODEL,"artifacts":artifacts}),
        )?;
        let mut envelope = json!({
            "manifest": STANDARD.encode(&payload),
            "signature": STANDARD.encode(key.sign(&payload).to_bytes())
        });
        let signed = serde_json::to_vec(&envelope)?;
        envelope["manifest"] = json!(STANDARD.encode(b"tampered"));
        assert!(manager.manifest(&serde_json::to_vec(&envelope)?).is_err());
        let manifest = manager.manifest(&signed)?;
        let (_, files) = manager.plan(&manifest, true)?;
        let (target, artifact) = &files[0];
        let part = target.with_added_extension("part");
        fs::write(&part, b"evil")?;
        assert!(download(&Client::new(), target, artifact).await.is_err());
        assert!(!target.exists());
        assert_eq!(part.metadata()?.len(), 0);
        fs::write(part, b"da")?;
        let handle = std::thread::spawn(move || {
            for i in 0..7 {
                let (mut socket, _) = server.accept().unwrap();
                let headers: Vec<_> = BufReader::new(&socket)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|l| !l.is_empty())
                    .collect();
                let (status, data) = match i {
                    0 => ("200 OK", signed.as_slice()),
                    1 => {
                        assert!(
                            headers
                                .iter()
                                .any(|v| v.eq_ignore_ascii_case("range: bytes=2-"))
                        );
                        (
                            "206 Partial Content\r\nContent-Range: bytes 2-3/4",
                            &b"ta"[..],
                        )
                    }
                    _ => ("200 OK", &b"data"[..]),
                };
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    data.len()
                )
                .unwrap();
                socket.write_all(data).unwrap();
            }
        });
        manager.install().await?;
        handle.join().unwrap();
        let assets = manager.verified()?;
        fs::write(assets.library, b"evil")?;
        assert!(manager.verified().is_err());
        Ok(())
    }

    #[test]
    fn rejects_symlinks_and_wrong_checksums() -> Result<()> {
        let home = tempfile::tempdir()?;
        let link = home.path().join("models");
        symlink(home.path(), &link)?;
        assert!(directory(home.path(), "models/child", true).is_err());
        assert!(!home.path().join("child").exists());
        let file = home.path().join("payload");
        fs::write(&file, b"real")?;
        symlink(&file, home.path().join("partial"))?;
        assert!(open(&home.path().join("partial"), true).is_err());
        assert!(
            verify(
                &file,
                &Artifact {
                    url: String::new(),
                    size: 4,
                    sha256: String::new()
                }
            )
            .is_err()
        );
        Ok(())
    }
}
