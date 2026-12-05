use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use pontia_cloud_client::CloudClient;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

const MAX_SIZE: u64 = 100 * 1024 * 1024;
const TEXT_LIMIT: usize = 2 * 1024 * 1024;

#[derive(Serialize)]
pub(super) struct Attachment {
    filename: String,
    size_bytes: u64,
    sha256: String,
    content_type: &'static str,
    #[serde(skip)]
    snapshot: File,
}

fn checked_filename(path: &Path) -> Result<&str, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid attachment filename")?;
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        ".env" | "id_rsa" | "id_ed25519" | ".netrc" | "credentials.json"
    ) || lower.starts_with(".env.")
        || [".pem", ".key", ".p12", ".pfx"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    {
        return Err(format!("remove sensitive attachment {name}"));
    }
    Ok(name)
}

pub(super) fn prepare(paths: &[PathBuf]) -> Result<Vec<Attachment>, String> {
    if paths.len() > 10 {
        return Err("a reply accepts at most ten attachments".into());
    }
    paths
        .iter()
        .map(|path| {
            let filename = checked_filename(path)?.to_owned();
            let target = path.canonicalize().map_err(|e| e.to_string())?;
            checked_filename(&target)?;
            let meta = target.metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() {
                return Err(format!("{filename} must be a regular file"));
            }
            if meta.len() > MAX_SIZE {
                return Err(format!("{filename} exceeds 100 MiB"));
            }
            let mut source = File::open(target).map_err(|e| e.to_string())?;
            // Upload the exact bytes scanned here, even if the source is edited during authorization.
            let mut snapshot = tempfile::tempfile().map_err(|e| e.to_string())?;
            let mut hash = Sha256::new();
            let mut size_bytes = 0;
            let mut buffer = vec![0; 64 * 1024];
            let mut sample = Vec::new();
            loop {
                let n = source.read(&mut buffer).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                size_bytes += n as u64;
                if size_bytes > MAX_SIZE {
                    return Err(format!("{filename} exceeds 100 MiB"));
                }
                let chunk = &buffer[..n];
                hash.update(chunk);
                snapshot.write_all(chunk).map_err(|e| e.to_string())?;
                if sample.len() < TEXT_LIMIT {
                    sample.extend_from_slice(&chunk[..n.min(TEXT_LIMIT - sample.len())]);
                }
            }
            let mut content_type = "application/octet-stream";
            if size_bytes <= TEXT_LIMIT as u64
                && !sample[..sample.len().min(8192)].contains(&0)
                && let Ok(text) = std::str::from_utf8(&sample)
            {
                super::check_secrets(text)?;
                content_type = "text/plain";
            }
            snapshot.rewind().map_err(|e| e.to_string())?;
            Ok(Attachment {
                filename,
                size_bytes,
                sha256: format!("{:x}", hash.finalize()),
                content_type,
                snapshot,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Grants {
    uploads: Vec<Grant>,
}
#[derive(Deserialize)]
struct Grant {
    file_id: Uuid,
    deduplicated: bool,
    upload_url: Option<String>,
}

pub(super) async fn upload(
    client: &CloudClient,
    request_id: Uuid,
    files: Vec<Attachment>,
) -> Result<Vec<Uuid>, String> {
    let response = client
        .post_json(
            "api/remote/cowork/reply/upload-grants",
            &serde_json::json!({"request_id":request_id,"files":files}),
        )
        .await
        .map_err(|error| match error.into_response() {
            Ok(response) => format!(
                "Cowork upload authorization failed (HTTP {})",
                response.status()
            ),
            Err(error) => error.to_string(),
        })?;
    let grants: Grants = response
        .json()
        .await
        .map_err(|_| "invalid Cowork upload grants")?;
    if grants.uploads.len() != files.len() {
        return Err("invalid Cowork upload grant count".into());
    }
    let origin = client.origin();
    let mut ids = Vec::with_capacity(files.len());
    for (file, grant) in files.into_iter().zip(grants.uploads) {
        if !grant.deduplicated {
            let url = origin
                .join(
                    grant
                        .upload_url
                        .as_deref()
                        .ok_or("missing Cowork upload URL")?,
                )
                .map_err(|_| "invalid Cowork upload URL")?;
            if url.origin() != origin.origin() || !url.path().starts_with("/api/cowork/uploads/") {
                return Err("invalid Cowork upload URL".into());
            }
            let body = reqwest::Body::wrap_stream(ReaderStream::new(tokio::fs::File::from_std(
                file.snapshot,
            )));
            let response = client
                .http()
                .put(url)
                .header(reqwest::header::CONTENT_LENGTH, file.size_bytes)
                .timeout(Duration::from_secs(30 + file.size_bytes / (128 * 1024)))
                .body(body)
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if !response.status().is_success() {
                return Err(format!(
                    "upload of {} failed (HTTP {})",
                    file.filename,
                    response.status()
                ));
            }
        }
        ids.push(grant.file_id);
    }
    Ok(ids)
}
