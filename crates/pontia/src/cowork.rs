mod attachments;

use std::{
    collections::{BTreeSet, HashMap},
    io::{self, IsTerminal},
    path::PathBuf,
};

use clap::{Args, Subcommand};
use pontia_cloud_client::{CloudClient, cowork::Reply};
use pontia_core::secret_scan;
use regex::Regex;
use reqwest::StatusCode;
use serde::Deserialize;
use uuid::{Uuid, Variant};

use pontia_config::AppConfig;

#[derive(Debug, Args)]
pub(crate) struct CoworkCommand {
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Read channel messages up to the message that triggered this request
    Context {
        #[arg(long, value_name = "UUIDv7", value_parser = request_id)]
        request_id: Uuid,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u8).range(1..=50))]
        limit: u8,
        /// Continue with messages older than this message
        #[arg(long, value_name = "MESSAGE_ID", value_parser = uuid_v7)]
        before: Option<Uuid>,
    },
    /// Publish a reply to the original Cowork channel
    Reply {
        #[arg(long, value_name = "UUIDv7", value_parser = request_id)]
        request_id: Uuid,
        /// Reply text (defaults to piped stdin)
        #[arg(long, value_name = "TEXT", conflicts_with = "stdin")]
        message: Option<String>,
        /// Read the reply from standard input until EOF
        #[arg(long)]
        stdin: bool,
        /// Attach a local file (repeat up to ten times)
        #[arg(long, value_name = "PATH")]
        file: Vec<PathBuf>,
    },
}

fn request_id(value: &str) -> Result<Uuid, String> {
    uuid_v7(value).map_err(|_| "expected a UUIDv7 request ID".into())
}

fn uuid_v7(value: &str) -> Result<Uuid, String> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.get_version_num() == 7 && id.get_variant() == Variant::RFC4122)
        .ok_or_else(|| "expected a UUIDv7".into())
}

pub(crate) async fn run(
    command: CoworkCommand,
    vars: &HashMap<String, String>,
) -> Result<String, String> {
    let config = AppConfig::from_vars(vars).map_err(|error| error.to_string())?;
    if !config.cowork.enabled {
        return Err("Cowork is disabled on this device".into());
    }
    let (request_id, message, stdin, file) = match command.action {
        Action::Context {
            request_id,
            limit,
            before,
        } => {
            let client = CloudClient::load(&config.pontia_home, vars)?
                .ok_or("run `pontia login` before reading Cowork context")?;
            return read_context(&client, request_id, limit, before).await;
        }
        Action::Reply {
            request_id,
            message,
            stdin,
            file,
        } => (request_id, message, stdin, file),
    };
    let files = attachments::prepare(&file)?;
    let message = match message {
        Some(message) => message,
        None if stdin || !io::stdin().is_terminal() => io::read_to_string(io::stdin().lock())
            .map_err(|error| format!("cannot read reply from stdin: {error}"))?,
        None if !files.is_empty() => String::new(),
        None => return Err("provide a reply with --message or --stdin".into()),
    };
    let body = if !files.is_empty() && message.trim().is_empty() {
        String::new()
    } else {
        prepare_body(&message, vars.get("HOME").map(String::as_str))?
    };
    let client = CloudClient::load(&config.pontia_home, vars)?
        .ok_or("run `pontia login` before replying")?;
    post_reply(&client, request_id, &body, files, vars).await
}

async fn acknowledge_local_reply(client: &CloudClient, vars: &HashMap<String, String>) {
    if let (Some(session), Some(token), Some(addr)) = (
        vars.get("PONTIA_SESSION_ID"),
        vars.get(pontia_runtime::SESSION_TOKEN_ENV),
        vars.get(pontia_bot::identity::TOOL_ADDR_ENV)
            .and_then(|addr| addr.parse::<std::net::SocketAddr>().ok()),
    ) {
        let _ = client
            .http()
            .post(format!("http://{addr}/local/bot/acknowledge-reply"))
            .timeout(std::time::Duration::from_secs(2))
            .bearer_auth(token)
            .json(&serde_json::json!({ "session_id": session }))
            .send()
            .await;
    }
}

async fn read_context(
    client: &CloudClient,
    request_id: Uuid,
    limit: u8,
    before: Option<Uuid>,
) -> Result<String, String> {
    let page = match client.request_context(request_id, limit, before).await {
        Ok(page) => page,
        Err(error) => {
            let response = error
                .into_response()
                .map_err(|e| format!("cannot read Cowork context: {e}"))?;
            let status = response.status();
            let error = response.json::<Rejection>().await.ok();
            let reason =
                error.map_or_else(|| status.to_string(), |r| format!("{status} ({})", r.error));
            return Err(format!("cannot read Cowork context: HTTP {reason}"));
        }
    };
    let mut lines: Vec<_> = page
        .messages
        .into_iter()
        .map(|m| format!("[{}] {} ({})\n{}", m.created_at, m.sender, m.id, m.body))
        .collect();
    lines.push(format!("has_more: {}", page.has_more));
    if let Some(cursor) = page.next_before {
        lines.push(format!(
            "pontia cowork context --request-id {request_id} --limit {limit} --before {cursor}"
        ));
    }
    Ok(lines.join("\n"))
}

#[derive(Deserialize)]
struct Rejection {
    error: String,
}

fn prepare_body(message: &str, home: Option<&str>) -> Result<String, String> {
    if message.trim().is_empty() {
        return Err("reply body is empty".into());
    }
    check_secrets(message)?;
    let mut roots = vec![r"\$HOME".to_owned()];
    if let Some(home) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| h.starts_with('/'))
    {
        roots.push(regex::escape(home));
    }
    // Keep the path separator so Windows paths stay relative in their original syntax.
    let profile_root = r"(?:/(?:Users|home)/|(?i:[a-z]:[\\/]Users[\\/]))";
    let name = r#"[^\\/\s`"'<>]+"#;
    roots.push(format!("{profile_root}{name}(?: +{name})*"));
    let prefix = Regex::new(&format!(
        r#"(?m)(^|[^\w./\\-])(?:{})([\\/])"#,
        roots.join("|")
    ))
    .unwrap();
    let relative = prefix.replace_all(message, "${1}.${2}");
    let profile = Regex::new(&format!(r"(?m)(^|[^\w./\\-]){profile_root}[\w.-]+")).unwrap();
    let body = profile.replace_all(&relative, "${1}.");
    if body.encode_utf16().count() > 16_000 {
        return Err("reply body exceeds 16000 UTF-16 code units".into());
    }
    Ok(body.into_owned())
}

fn check_secrets(message: &str) -> Result<(), String> {
    let categories: BTreeSet<_> = secret_scan::scan(message)
        .into_iter()
        .map(|f| f.category)
        .collect();
    if !categories.is_empty() {
        let types: Vec<_> = categories.into_iter().map(|c| c.label()).collect();
        return Err(format!(
            "reply contains suspected {}. Remove the sensitive content and retry.",
            types.join(", ")
        ));
    }
    Ok(())
}

async fn post_reply(
    client: &CloudClient,
    request_id: Uuid,
    body: &str,
    files: Vec<attachments::Attachment>,
    vars: &HashMap<String, String>,
) -> Result<String, String> {
    let attachment_ids = if files.is_empty() {
        Vec::new()
    } else {
        attachments::upload(client, request_id, files).await?
    };
    let error = match client
        .reply(&Reply {
            request_id,
            body,
            attachment_ids: &attachment_ids,
        })
        .await
    {
        Ok(reply) => {
            let mut receipt = format!(
                "Cowork request {request_id} replied to with message {} (channel sequence {}).",
                reply.id, reply.seq
            );
            if !reply.attachments.is_empty() {
                receipt.push_str(&format!(" Attachments: {}.", reply.attachments.len()));
            }
            if reply.sender_left {
                receipt.push_str(" The original requester is no longer on the team.");
            }
            acknowledge_local_reply(client, vars).await;
            return Ok(receipt);
        }
        Err(error) => error,
    };
    let response = error.into_response().map_err(|e| {
        if e.is_decode() {
            "invalid Cowork reply receipt".to_string()
        } else {
            format!("cannot send Cowork reply: {e}")
        }
    })?;
    let status = response.status();
    let rejection = response.json::<Rejection>().await.ok();
    let reason = match status {
        StatusCode::UNAUTHORIZED => "credential rejected. Run `pontia login` again",
        StatusCode::FORBIDDEN => {
            "you lack write permission for this request, possibly because you were removed from the team"
        }
        StatusCode::NOT_FOUND => "Cowork request not found",
        StatusCode::CONFLICT => "the request state conflicts with this reply",
        StatusCode::GONE => match rejection.as_ref().map(|r| r.error.as_str()) {
            Some("channel_archived") => "the channel has been archived",
            Some("team_archived") => "the team has been archived",
            Some("request_expired") => "the request has expired",
            _ => "the request is no longer available",
        },
        StatusCode::SERVICE_UNAVAILABLE => "the Cowork service is temporarily unavailable",
        _ => "the Cowork service rejected the reply",
    };
    let detail = match rejection {
        Some(rejection) => format!(" ({})", rejection.error),
        None => String::new(),
    };
    let mut message = format!("HTTP {status}: {reason}{detail}");
    if matches!(status, StatusCode::FORBIDDEN | StatusCode::GONE) {
        message.push_str(". Your local Bot conversation is untouched.");
    }
    Err(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use clap::Parser;
    use reqwest::Url;
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    const ID: &str = "0199791c-6600-7000-8000-000000000001";

    #[tokio::test]
    async fn disabled_device_rejects_reply_before_loading_credentials() {
        let home = tempfile::tempdir().unwrap();
        pontia_config::set_cowork_enabled(home.path(), false).unwrap();
        let vars = HashMap::from([("PONTIA_HOME".into(), home.path().display().to_string())]);
        let command = CoworkCommand {
            action: Action::Reply {
                request_id: Uuid::now_v7(),
                message: Some("reply".into()),
                stdin: false,
                file: vec![],
            },
        };
        assert!(run(command, &vars).await.unwrap_err().contains("disabled"));
    }

    #[test]
    fn paths_are_relative_to_each_profile() {
        let body = "See `/mnt/custom home/project`, $HOME/doc, /Users/alice/src/lib.rs,\n/home/bob/main.rs and C:\\Users\\Jane Doe\\repo\\file. https://example.org/home/alice/src";
        assert_eq!(
            prepare_body(body, Some("/mnt/custom home")).unwrap(),
            "See `./project`, ./doc, ./src/lib.rs,\n./main.rs and .\\repo\\file. https://example.org/home/alice/src"
        );
    }

    #[tokio::test]
    async fn oversized_reply_with_attachment_is_rejected_locally() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"notes").unwrap();
        let vars = HashMap::from([("PONTIA_HOME".into(), dir.path().display().to_string())]);
        let limit = "🙂".repeat(8000);
        assert_eq!(prepare_body(&limit, None).unwrap(), limit);
        let command = CoworkCommand {
            action: Action::Reply {
                request_id: Uuid::now_v7(),
                message: Some(limit + "a"),
                stdin: false,
                file: vec![path],
            },
        };
        assert!(run(command, &vars).await.unwrap_err().contains("16000"));
    }

    #[test]
    fn sensitive_types_are_reported_without_exposing_the_secret() {
        let secret = ["sk-proj-", "0123456789abcdefghij"].concat();
        let header = ["-----BEGIN ", "OPENSSH PRIVATE KEY-----"].concat();
        let body = format!("/home/bob/file {secret}\n{header}");
        let error = prepare_body(&body, None).unwrap_err();
        assert!(error.contains("API key") && error.contains("private key"));
        assert!(!error.contains(&secret));
    }

    #[test]
    fn accepts_development_text_and_relativizes_paths() {
        assert_eq!(
            prepare_body("export API_KEY=example in /home/alice/app", None).unwrap(),
            "export API_KEY=example in ./app"
        );
    }

    #[test]
    fn rejects_tokens_and_assigned_credentials() {
        for input in [
            &["github_pat_", "0123456789abcdef"].concat(),
            &["Authorization: Bearer ", "0123456789abcdef"].concat(),
            &[r#"{"api_key": ""#, "0123456789abcdef", r#""}"#].concat(),
            &["eyJ", "ABCDEF.ghijkl.012345"].concat(),
        ] {
            assert!(prepare_body(input, None).is_err(), "{input}");
        }
    }

    #[test]
    fn context_parses_paging_options() {
        let parse = |args: &[&str]| {
            crate::Cli::try_parse_from(
                ["pontia", "cowork", "context", "--request-id", ID]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
        };
        assert!(parse(&[]).is_ok());
        assert!(parse(&["--before", ID, "--limit", "50"]).is_ok());
        assert!(parse(&["--before", "invalid"]).is_err());
        for limit in ["0", "51"] {
            assert!(parse(&["--limit", limit]).is_err());
        }
    }

    #[tokio::test]
    async fn context_sends_credentials_and_formats_messages_and_continuation() {
        let id = request_id(ID).unwrap();
        let cursor = Uuid::now_v7();
        let client = server(Router::new().route("/api/remote/cowork/context", post(move |headers: HeaderMap, Json(input): Json<Value>| async move {
            assert_eq!(headers["authorization"], "Bearer test-token");
            assert_eq!(input, json!({"request_id": id, "limit": 1, "before": id}));
            Json(json!({"messages":[{"id":cursor,"created_at":"2026-12-05T00:00:00Z","sender":"Alice","body":"first line\nsecond line"}],"has_more":true,"next_before":cursor}))
        }))).await;
        let output = read_context(&client, id, 1, Some(id)).await.unwrap();
        for value in [
            "Alice",
            "2026-12-05T00:00:00Z",
            "first line\nsecond line",
            "has_more: true",
            &format!("--before {cursor}"),
        ] {
            assert!(output.contains(value));
        }
    }

    #[test]
    fn cli_checks_uuid_version_and_message_source() {
        let parse = |id, args: &[&str]| {
            crate::Cli::try_parse_from(
                ["pontia", "cowork", "reply", "--request-id", id]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
        };
        assert!(parse(ID, &["--file", "a", "--file", "b"]).is_ok());
        assert!(parse(ID, &["--stdin"]).is_ok());
        assert!(parse(ID, &["--stdin", "--message", "text"]).is_err());
        assert!(parse("0199791c-6600-4000-8000-000000000001", &["--stdin"]).is_err());
    }

    #[test]
    fn rejects_credentials_and_oversized_or_nonregular_attachments() {
        let dir = tempfile::tempdir().unwrap();
        for filename in [
            ".env",
            ".ENV.local",
            "private.PEM",
            "server.key",
            "id_rsa",
            "id_ed25519",
            ".netrc",
            "credentials.json",
            "sign.p12",
            "sign.pfx",
        ] {
            let path = dir.path().join(filename);
            std::fs::write(&path, b"data").unwrap();
            assert!(attachments::prepare(&[path]).is_err());
        }
        let path = dir.path().join("notes.txt");
        let secret = ["sk-proj-", "0123456789abcdefghij"].concat();
        std::fs::write(&path, &secret).unwrap();
        let err = attachments::prepare(std::slice::from_ref(&path))
            .err()
            .unwrap();
        assert!(err.contains("API key") && !err.contains(&secret));
        std::fs::File::create(&path)
            .unwrap()
            .set_len(100 * 1024 * 1024 + 1)
            .unwrap();
        assert!(attachments::prepare(&[path]).is_err());
        assert!(attachments::prepare(&[dir.path().to_owned()]).is_err());
    }

    #[tokio::test]
    async fn attachment_only_reply_uploads_only_missing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("existing.txt"), dir.path().join("new.txt")];
        std::fs::write(&paths[0], b"one").unwrap();
        std::fs::write(&paths[1], b"two").unwrap();
        let files = attachments::prepare(&paths).unwrap();
        std::fs::write(&paths[1], b"changed").unwrap();
        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        let grants = post(
            move |headers: HeaderMap, Json(input): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer test-token");
                assert_eq!(input["request_id"], ID);
                let files = input["files"].as_array().unwrap();
                assert_eq!(files.len(), 2);
                assert_eq!(files[0]["filename"], "existing.txt");
                assert_eq!(files[1]["filename"], "new.txt");
                assert_eq!(
                    files[1]["sha256"],
                    "3fc4ccfe745870e2c0d99f71f30ff0656c8dedd41cc1d7d3d376b0dbe685e2f3"
                );
                Json(json!({"uploads": [
                    {"file_id": first, "deduplicated": true},
                    {"file_id": second, "deduplicated": false, "upload_url": "/api/cowork/uploads/ticket"}
                ]}))
            },
        );
        let put = axum::routing::put(|headers: HeaderMap, data: axum::body::Bytes| async move {
            assert!(!headers.contains_key("authorization"));
            assert_eq!(data.as_ref(), b"two");
        });
        let publish = post(move |Json(input): Json<Value>| async move {
            assert_eq!(
                input,
                json!({"request_id":ID,"body":"","attachment_ids":[first,second]})
            );
            Json(json!({"id":Uuid::now_v7(),"seq":2,"attachments":[{"id":first},{"id":second}]}))
        });
        let client = server(
            Router::new()
                .route("/api/remote/cowork/reply/upload-grants", grants)
                .route("/api/cowork/uploads/ticket", put)
                .route("/api/remote/cowork/reply", publish),
        )
        .await;
        let result = post_reply(&client, request_id(ID).unwrap(), "", files, &HashMap::new())
            .await
            .unwrap();
        assert!(result.contains("Attachments: 2"));
    }

    #[tokio::test]
    async fn rejects_a_batch_with_missing_grants() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"notes").unwrap();
        let files = attachments::prepare(&[path]).unwrap();
        let client = server(Router::new().route(
            "/api/remote/cowork/reply/upload-grants",
            post(|| async { Json(json!({"uploads": []})) }),
        ))
        .await;
        let error = post_reply(&client, request_id(ID).unwrap(), "", files, &HashMap::new())
            .await
            .unwrap_err();
        assert!(error.contains("grant count"));
    }

    async fn server(app: Router) -> CloudClient {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        CloudClient::new(
            Url::parse(&format!("http://{addr}")).unwrap(),
            "test-token".into(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn sends_authenticated_reply_and_displays_receipt() {
        let message_id = Uuid::now_v7();
        let client = server(Router::new().route(
            "/api/remote/cowork/reply",
            post(
                move |headers: HeaderMap, Json(input): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer test-token");
                    assert_eq!(input, json!({"request_id": ID, "body": "first\nsecond"}));
                    Json(json!({"id": message_id, "seq": 17}))
                },
            ),
        ))
        .await;
        let output = post_reply(
            &client,
            request_id(ID).unwrap(),
            "first\nsecond",
            vec![],
            &HashMap::new(),
        )
        .await
        .unwrap();
        assert!(output.contains(&message_id.to_string()) && output.contains("17"));
    }

    #[tokio::test]
    async fn repeated_cloud_receipts_acknowledge_the_session_even_when_local_ack_fails() {
        let message = Uuid::now_v7();
        let (acks, mut received) = tokio::sync::mpsc::unbounded_channel();
        let client = server(
            Router::new()
                .route(
                    "/api/remote/cowork/reply",
                    post(move || async move { Json(json!({"id":message,"seq":1})) }),
                )
                .route(
                    "/local/bot/acknowledge-reply",
                    post(move |headers: HeaderMap, Json(body): Json<Value>| {
                        let acks = acks.clone();
                        async move {
                            acks.send((headers["authorization"].clone(), body)).unwrap();
                            StatusCode::SERVICE_UNAVAILABLE
                        }
                    }),
                ),
        )
        .await;
        let vars = HashMap::from([
            ("PONTIA_SESSION_ID".into(), "session".into()),
            (
                pontia_runtime::SESSION_TOKEN_ENV.into(),
                "local-token".into(),
            ),
            (
                pontia_bot::identity::TOOL_ADDR_ENV.into(),
                client.origin().authority().to_string(),
            ),
        ]);
        for _ in 0..2 {
            let receipt = post_reply(&client, request_id(ID).unwrap(), "reply", vec![], &vars)
                .await
                .unwrap();
            assert!(receipt.contains(&message.to_string()));
            let (authorization, body) = received.try_recv().unwrap();
            assert_eq!(authorization, "Bearer local-token");
            assert_eq!(body, json!({"session_id":"session"}));
        }
    }

    #[tokio::test]
    async fn receipt_identifies_when_the_original_requester_has_left() {
        let message_id = Uuid::now_v7();
        let client =
            server(Router::new().route(
                "/api/remote/cowork/reply",
                post(move || async move {
                    Json(json!({"id": message_id, "seq": 17, "sender_left": true}))
                }),
            ))
            .await;
        let output = post_reply(
            &client,
            request_id(ID).unwrap(),
            "reply",
            vec![],
            &HashMap::new(),
        )
        .await
        .unwrap();
        assert!(output.contains(&message_id.to_string()) && output.contains("channel sequence 17"));
        assert!(output.contains("original requester is no longer on the team"));
    }

    #[tokio::test]
    async fn reports_domain_errors_with_status() {
        for (status, code, explanation) in [
            (
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "pontia login",
            ),
            (StatusCode::FORBIDDEN, "forbidden", "removed from the team"),
            (
                StatusCode::GONE,
                "channel_archived",
                "channel has been archived",
            ),
            (StatusCode::GONE, "team_archived", "team has been archived"),
            (StatusCode::GONE, "request_expired", "request has expired"),
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "cowork_unavailable",
                "temporarily unavailable",
            ),
            (StatusCode::NOT_FOUND, "not_found", "request not found"),
            (
                StatusCode::CONFLICT,
                "invalid_state",
                "request state conflicts",
            ),
        ] {
            let client = server(Router::new().route(
                "/api/remote/cowork/reply",
                post(move || async move { (status, Json(json!({"error": code}))) }),
            ))
            .await;
            let error = post_reply(
                &client,
                request_id(ID).unwrap(),
                "reply",
                vec![],
                &HashMap::new(),
            )
            .await
            .unwrap_err();
            assert!(
                error.contains(status.as_str())
                    && error.contains(code)
                    && error.contains(explanation),
                "{error}"
            );
            if matches!(status, StatusCode::FORBIDDEN | StatusCode::GONE) {
                assert!(error.contains("local Bot conversation is untouched"));
            }
        }
    }
}
