use std::{
    collections::HashMap,
    io::{self, IsTerminal},
    time::Duration,
};

use clap::{Args, Subcommand};
use regex::{Regex, RegexSet};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use uuid::{Uuid, Variant};

use crate::login;

#[derive(Debug, Args)]
pub(crate) struct CoworkCommand {
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, Subcommand)]
enum Action {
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
        /// Acknowledge and send potentially sensitive content
        #[arg(long)]
        allow_sensitive: bool,
    },
}

fn request_id(value: &str) -> Result<Uuid, String> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.get_version_num() == 7 && id.get_variant() == Variant::RFC4122)
        .ok_or_else(|| "expected a UUIDv7 request ID".into())
}

pub(crate) async fn run(
    command: CoworkCommand,
    vars: &HashMap<String, String>,
) -> Result<String, String> {
    let Action::Reply {
        request_id,
        message,
        stdin,
        allow_sensitive,
    } = command.action;
    let message = match message {
        Some(message) => message,
        None if stdin || !io::stdin().is_terminal() => io::read_to_string(io::stdin().lock())
            .map_err(|error| format!("cannot read reply from stdin: {error}"))?,
        None => return Err("provide a reply with --message or --stdin".into()),
    };
    let body = prepare_body(
        &message,
        vars.get("HOME").map(String::as_str),
        allow_sensitive,
    )?;
    let token = login::saved_token(vars)?.ok_or("run `pontia login` before replying")?;
    post_reply(
        login::auth_origin(vars)?,
        &token,
        request_id,
        &body,
        allow_sensitive,
    )
    .await
}

// Keep these credential families aligned with apps/cowork/src/sensitive-scanner.ts.
const FINDINGS: &[(&str, &str)] = &[
    (
        "private key",
        r"(?i)-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    ),
    (
        "API key",
        r"\b(?:sk-[\w-]{12,}|AKIA[A-Z0-9]{16}|AIza[\w-]{35}|xai-[\w-]{16,})",
    ),
    (
        "access token",
        r"\b(?:gh[pousr]_\w{16,}|github_pat_\w{16,}|eyJ[\w-]+\.[\w-]+\.[\w-]+|ptr_v1_[\w-]+)",
    ),
    (
        "credential",
        r#"(?i)\b(?:bearer\s+|(?:api[_-]?key|(?:access[_-]?)?token|secret|password)["']?\s*[:=]\s*["']?)[^\s"']{6,}"#,
    ),
];

fn prepare_body(
    message: &str,
    home: Option<&str>,
    allow_sensitive: bool,
) -> Result<String, String> {
    if message.trim().is_empty() {
        return Err("reply body is empty".into());
    }
    if !allow_sensitive {
        let patterns = RegexSet::new(FINDINGS.iter().map(|(_, pattern)| pattern)).unwrap();
        let types: Vec<_> = patterns
            .matches(message)
            .iter()
            .map(|i| FINDINGS[i].0)
            .collect();
        if !types.is_empty() {
            return Err(format!(
                "reply contains suspected {}. Review it or pass --allow-sensitive to send.",
                types.join(", ")
            ));
        }
    }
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
    Ok(profile.replace_all(&relative, "${1}.").into_owned())
}

#[derive(Deserialize)]
struct Published {
    id: Uuid,
    seq: u64,
    #[serde(default)]
    sender_left: bool,
}

async fn post_reply(
    origin: Url,
    token: &str,
    request_id: Uuid,
    body: &str,
    allow_sensitive: bool,
) -> Result<String, String> {
    let client = login::http_client_builder(Client::builder().timeout(Duration::from_secs(15)))?
        .build()
        .map_err(|e| e.to_string())?;
    let url = origin
        .join("api/remote/cowork/reply")
        .map_err(|e| e.to_string())?;
    let response = client
        .post(url)
        .bearer_auth(token)
        .json(&serde_json::json!({
            "request_id": request_id,
            "body": body,
            "sensitive_override_ack": allow_sensitive,
        }))
        .send()
        .await
        .map_err(|e| format!("cannot send Cowork reply: {e}"))?;
    let status = response.status();
    if status == StatusCode::OK {
        let reply: Published = response
            .json()
            .await
            .map_err(|_| "invalid Cowork reply receipt".to_string())?;
        let mut receipt = format!(
            "Cowork request {request_id} replied to with message {} (channel sequence {}).",
            reply.id, reply.seq
        );
        if reply.sender_left {
            receipt.push_str(" The original requester is no longer on the team.");
        }
        return Ok(receipt);
    }
    #[derive(Deserialize)]
    struct Rejection {
        error: String,
        #[serde(default)]
        findings: Vec<String>,
    }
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
        StatusCode::UNPROCESSABLE_ENTITY => {
            "sensitive content detected. Review the reply or pass --allow-sensitive"
        }
        _ => "the Cowork service rejected the reply",
    };
    let detail = match rejection {
        Some(rejection) if !rejection.findings.is_empty() => {
            format!(" ({}: {})", rejection.error, rejection.findings.join(", "))
        }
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
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    const ID: &str = "0199791c-6600-7000-8000-000000000001";

    #[test]
    fn paths_are_relative_to_each_profile() {
        let body = "See `/mnt/custom home/project`, $HOME/doc, /Users/alice/src/lib.rs,\n/home/bob/main.rs and C:\\Users\\Jane Doe\\repo\\file. https://example.org/home/alice/src";
        assert_eq!(
            prepare_body(body, Some("/mnt/custom home"), false).unwrap(),
            "See `./project`, ./doc, ./src/lib.rs,\n./main.rs and .\\repo\\file. https://example.org/home/alice/src"
        );
    }

    #[test]
    fn sensitive_types_are_reported_without_exposing_the_secret() {
        let secret = "sk-exampleexampleexample";
        let body = format!("/home/bob/file {secret}\n-----BEGIN OPENSSH PRIVATE KEY-----");
        let error = prepare_body(&body, None, false).unwrap_err();
        assert!(error.contains("API key") && error.contains("private key"));
        assert!(!error.contains(secret));
        assert_eq!(
            prepare_body(&body, None, true).unwrap(),
            format!("./file {secret}\n-----BEGIN OPENSSH PRIVATE KEY-----")
        );
    }

    #[test]
    fn rejects_tokens_and_assigned_credentials() {
        for input in [
            "github_pat_exampleexampleexample",
            "Authorization: Bearer abc123",
            r#"{"api_key": "abcdef"}"#,
            "eyJhbGci.payload.signature",
        ] {
            assert!(prepare_body(input, None, false).is_err(), "{input}");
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
        assert!(parse(ID, &["--stdin", "--allow-sensitive"]).is_ok());
        assert!(parse(ID, &["--stdin", "--message", "text"]).is_err());
        assert!(parse("0199791c-6600-4000-8000-000000000001", &["--stdin"]).is_err());
    }

    async fn server(app: Router) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Url::parse(&format!("http://{addr}")).unwrap()
    }

    #[tokio::test]
    async fn sends_authenticated_reply_and_displays_receipt() {
        let message_id = Uuid::now_v7();
        for ack in [false, true] {
            let origin = server(Router::new().route("/api/remote/cowork/reply", post(move |headers: HeaderMap, Json(input): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer test-token");
                assert_eq!(input, json!({"request_id": ID, "body": "first\nsecond", "sensitive_override_ack": ack}));
                Json(json!({"id": message_id, "seq": 17}))
            }))).await;
            let output = post_reply(
                origin,
                "test-token",
                request_id(ID).unwrap(),
                "first\nsecond",
                ack,
            )
            .await
            .unwrap();
            assert!(output.contains(&message_id.to_string()) && output.contains("17"));
        }
    }

    #[tokio::test]
    async fn receipt_identifies_when_the_original_requester_has_left() {
        let message_id = Uuid::now_v7();
        let origin =
            server(Router::new().route(
                "/api/remote/cowork/reply",
                post(move || async move {
                    Json(json!({"id": message_id, "seq": 17, "sender_left": true}))
                }),
            ))
            .await;
        let output = post_reply(
            origin,
            "test-token",
            request_id(ID).unwrap(),
            "reply",
            false,
        )
        .await
        .unwrap();
        assert!(output.contains(&message_id.to_string()) && output.contains("channel sequence 17"));
        assert!(output.contains("original requester is no longer on the team"));
    }

    #[tokio::test]
    async fn reports_domain_errors_with_status_and_sensitive_findings() {
        for (status, code, explanation) in [
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "sensitive_content_detected",
                "--allow-sensitive",
            ),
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
            let origin = server(Router::new().route(
                "/api/remote/cowork/reply",
                post(move || async move {
                    let mut body = json!({"error": code});
                    if status == StatusCode::UNPROCESSABLE_ENTITY {
                        body["findings"] = json!(["private_key"]);
                    }
                    (status, Json(body))
                }),
            ))
            .await;
            let error = post_reply(
                origin,
                "test-token",
                request_id(ID).unwrap(),
                "reply",
                false,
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
            if status == StatusCode::UNPROCESSABLE_ENTITY {
                assert!(error.contains("private_key"));
            }
        }
    }
}
