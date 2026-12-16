use super::*;
use std::fmt::Write;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Format {
    title_field: Option<String>,
    summary_fields: Vec<String>,
}
impl Format {
    pub(super) fn valid(&self) -> bool {
        self.title_field
            .iter()
            .chain(&self.summary_fields)
            .all(|p| valid_path(p))
    }
}
fn valid_path(path: &str) -> bool {
    path.split('.').count() <= 8
        && path.split('.').all(|key| {
            !key.is_empty()
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
}
fn field<'a>(json: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(json, |v, k| v.get(k))
}
fn bounded(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(8192));
    while serde_json::to_string(&text).unwrap().len() > 8100 {
        text.truncate(text.floor_char_boundary(text.len() * 9 / 10));
    }
    text
}

fn write_field(out: &mut String, path: &str, value: &Value) {
    match value {
        Value::String(text) => writeln!(out, "{path}: {text}"),
        _ => writeln!(out, "{path}: {value}"),
    }
    .unwrap();
}

impl Config {
    pub(super) fn render(
        &self,
        h: &HeaderMap,
        body: &[u8],
        json: &Value,
        event: &str,
    ) -> (usize, String) {
        let mut out = format!("Event: {event:.256}\n");
        let mut metadata_len = out.len();
        if self.github()
            && matches!(
                event,
                "issues" | "pull_request" | "push" | "release" | "workflow_run" | "issue_comment"
            )
        {
            for path in [
                "repository.full_name",
                "action",
                "number",
                "issue.number",
                "sender.login",
                "ref",
                "pull_request.base.ref",
                "workflow_run.head_branch",
                "workflow_run.conclusion",
                "head_commit.url",
                "pull_request.html_url",
                "issue.html_url",
                "release.html_url",
                "comment.html_url",
                "workflow_run.html_url",
                "issue.title",
                "pull_request.title",
                "workflow_run.name",
                "release.name",
                "head_commit.message",
                "comment.body",
                "release.body",
                "pull_request.body",
                "issue.body",
            ] {
                if let Some(v) = field(json, path).filter(|v| !v.is_null()) {
                    if path.ends_with("url")
                        && !v
                            .as_str()
                            .is_some_and(|s| s.starts_with("https://github.com/"))
                    {
                        continue;
                    }
                    write_field(&mut out, path, v);
                }
            }
        } else {
            if let Some((_, id)) = self.delivery(h) {
                writeln!(out, "Delivery: {id:.256}").unwrap();
            }
            if let Some(t) = header(h, "content-type") {
                writeln!(out, "Content-Type: {t:.256}").unwrap();
            }
            metadata_len = out.len();
            let Ok(utf8) = std::str::from_utf8(body) else {
                write!(
                    out,
                    "{} bytes, SHA-256: {:x}",
                    body.len(),
                    Sha256::digest(body)
                )
                .unwrap();
                return (metadata_len, bounded(out));
            };
            for path in self
                .format
                .title_field
                .iter()
                .chain(&self.format.summary_fields)
            {
                if let Some(v) = field(json, path) {
                    write_field(&mut out, path, v);
                }
                if out.len() > 8192 {
                    break;
                }
            }
            if self.format.summary_fields.is_empty() {
                if !json.is_null() {
                    write!(out, "{json}").unwrap()
                } else {
                    out.push_str(utf8)
                }
            }
        }
        (metadata_len, bounded(out))
    }
}
