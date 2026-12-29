use super::ApiError;
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use pontia_application::{
    AppState,
    session_files::{FileContent, FileContentError, SessionFileService},
};
use serde::Deserialize;
use std::time::UNIX_EPOCH;
use tokio::io::AsyncReadExt;

#[derive(Deserialize)]
pub struct FileContentQuery {
    path: std::path::PathBuf,
}

pub async fn inspect_path(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<FileContentQuery>,
) -> Result<Response, ApiError> {
    let inspection = SessionFileService::new(state.db(), state.pontia_home().to_owned())
        .inspect(&session_id, query.path)
        .await
        .map_err(file_error)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(inspection),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteFileRequest {
    text: String,
    expected_version: String,
}

pub async fn write_file_content(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<FileContentQuery>,
    axum::Json(request): axum::Json<WriteFileRequest>,
) -> Result<Response, ApiError> {
    let version = SessionFileService::new(state.db(), state.pontia_home().to_owned())
        .write_content(
            &session_id,
            query.path,
            request.text,
            request.expected_version,
        )
        .await
        .map_err(file_error)?;
    Ok(axum::Json(serde_json::json!({ "version": version })).into_response())
}

pub async fn path_file_content(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<FileContentQuery>,
) -> Result<Response, ApiError> {
    let content = SessionFileService::new(state.db(), state.pontia_home().to_owned())
        .path_content(&session_id, query.path)
        .await;
    file_response(content)
}

#[derive(Deserialize)]
pub struct MarkdownImageQuery {
    document: std::path::PathBuf,
    path: std::path::PathBuf,
}

pub async fn markdown_image(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<MarkdownImageQuery>,
) -> Result<Response, ApiError> {
    let content = SessionFileService::new(state.db(), state.pontia_home().to_owned())
        .markdown_image(&session_id, query.document, query.path)
        .await;
    file_response(content)
}

fn file_error(e: FileContentError) -> ApiError {
    match e {
        FileContentError::NotFound => ApiError::not_found(e.to_string()),
        FileContentError::Forbidden => {
            ApiError::custom(StatusCode::FORBIDDEN, "forbidden", e.to_string())
        }
        FileContentError::InvalidText => {
            ApiError::custom(StatusCode::BAD_REQUEST, "invalid_text", e.to_string())
        }
        FileContentError::Conflict => {
            ApiError::custom(StatusCode::CONFLICT, "file_conflict", e.to_string())
        }
        FileContentError::PathChanged => {
            ApiError::custom(StatusCode::CONFLICT, "file_path_changed", e.to_string())
        }
        FileContentError::UnsupportedImage => ApiError::custom(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_image",
            e.to_string(),
        ),
        FileContentError::EditTooLarge
        | FileContentError::TooLarge
        | FileContentError::ImageTooLarge => ApiError::custom(
            StatusCode::PAYLOAD_TOO_LARGE,
            "file_too_large",
            e.to_string(),
        ),
        FileContentError::Internal(error) => error.into(),
    }
}

fn file_response(content: Result<FileContent, FileContentError>) -> Result<Response, ApiError> {
    let content = content.map_err(file_error)?;
    let (etag, body) = if let Some(snapshot) = content.snapshot {
        (snapshot.version, Body::from(snapshot.bytes))
    } else {
        let modified = content
            .file
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map_err(pontia_core::Error::from)?
            .duration_since(UNIX_EPOCH)
            .map_err(|error| pontia_core::Error::Io(std::io::Error::other(error)))?;
        let etag = format!("W/\"{}-{}\"", content.size, modified.as_nanos());
        let mut reader = tokio::fs::File::from_std(content.file).take(content.size);
        let stream = async_stream::try_stream! {
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let count = reader.read(&mut buffer).await?;
                if count == 0 { break; }
                yield bytes::Bytes::copy_from_slice(&buffer[..count]);
            }
        };
        let stream: std::pin::Pin<
            Box<dyn tokio_stream::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send>,
        > = Box::pin(stream);
        (etag, Body::from_stream(stream))
    };
    let encoded: String = content.name.bytes().map(|b| format!("%{b:02X}")).collect();
    Ok((
        [
            (header::CONTENT_TYPE, content.media_type.to_owned()),
            (header::CONTENT_LENGTH, content.size.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename*=UTF-8''{encoded}"),
            ),
            (header::ETAG, etag),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        body,
    )
        .into_response())
}
