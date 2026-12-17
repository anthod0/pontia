use super::*;
pub(super) fn render(event: &str, j: &Value) -> (usize, String) {
    let text = |p: &str| match crate::source::rules::field(j, p) {
        Some(Value::String(s)) => s.chars().take(256).collect::<String>(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let mut content = Vec::new();
    let mut external = |key: &str, value: String| {
        if !value.is_empty() {
            content.push(format!("{key}: {value}"));
        }
    };
    let action = text("action");
    let mut lines = vec![format!(
        "GitHub Event: {}",
        event.chars().take(80).collect::<String>()
    )];
    if !action.is_empty() {
        lines[0].push_str(&format!(" ({action})"))
    }
    if event == "pull_request" && merged(j) {
        lines[0].push_str(" (merged)")
    }
    let mut add = |key: &str, value: String| {
        if !value.is_empty() {
            lines.push(format!("{key}: {value}"))
        }
    };
    add("Repository", text("repository.full_name"));
    let (url, body) = match event {
        "issues" | "issue_comment" => {
            add("Issue", format!("#{}", text("issue.number")));
            external("Title", text("issue.title"));
            external(
                "Labels",
                labels(j, event)
                    .take(16)
                    .collect::<Vec<_>>()
                    .join(", ")
                    .chars()
                    .take(256)
                    .collect(),
            );
            if event == "issues" {
                ("issue.html_url", "issue.body")
            } else {
                ("comment.html_url", "comment.body")
            }
        }
        "pull_request" | "pull_request_review" => {
            add("PR", format!("#{}", text("pull_request.number")));
            external("Title", text("pull_request.title"));
            add(
                "Branches",
                format!(
                    "{} → {}",
                    text("pull_request.head.ref"),
                    text("pull_request.base.ref")
                ),
            );
            if event == "pull_request_review" {
                add("Review", text("review.state"));
                ("review.html_url", "review.body")
            } else {
                ("pull_request.html_url", "pull_request.body")
            }
        }
        "workflow_run" => {
            external("Workflow", text("workflow_run.name"));
            add(
                "Workflow run",
                format!(
                    "#{}, attempt {}",
                    text("workflow_run.run_number"),
                    text("workflow_run.run_attempt")
                ),
            );
            add("Branch", text("workflow_run.head_branch"));
            add("Conclusion", text("workflow_run.conclusion"));
            ("workflow_run.html_url", "")
        }
        "release" => {
            add("Tag", text("release.tag_name"));
            external("Release", text("release.name"));
            add("Target", text("release.target_commitish"));
            if j["release"]["prerelease"] == true {
                add("Prerelease", "yes".into())
            }
            ("release.html_url", "release.body")
        }
        "push" => {
            let r = text("ref");
            let (kind, name) = if let Some(t) = r.strip_prefix("refs/tags/") {
                ("Tag", t)
            } else {
                ("Branch", r.trim_start_matches("refs/heads/"))
            };
            if j["deleted"] == true {
                add(&format!("{kind} deleted"), name.into())
            } else {
                add(kind, name.into())
            }
            add(
                "Commits",
                j["commits"].as_array().map_or(0, Vec::len).to_string(),
            );
            add("Pusher", text("pusher.name"));
            ("compare", "head_commit.message")
        }
        _ => ("", ""),
    };
    add("Actor", text("sender.login"));
    if let Some(link) = crate::source::rules::field(j, url)
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://github.com/") && !u.contains(char::is_whitespace))
    {
        add("URL", link.chars().take(1024).collect())
    }
    if !body.is_empty()
        && let Some(s) = crate::source::rules::field(j, body).and_then(Value::as_str)
    {
        external("Body", s.chars().take(2000).collect())
    }
    for line in &mut lines {
        *line = line.replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ");
    }
    let mut text = lines.join("\n");
    text.push('\n');
    let metadata_len = text.len();
    text.push_str(&content.join("\n"));
    (metadata_len, text)
}
