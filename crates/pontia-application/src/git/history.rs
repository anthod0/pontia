//! Branches, commit history and commit contents. Everything here reads committed objects
//! only; nothing checks out a branch or touches the work tree.

use super::{
    changes::{MAX_CHANGED_FILES, Numstat, parse_numstat},
    command::GitCommand,
    diff::{DiffHunkView, MAX_DIFF_BYTES, parse_unified_diff, validate_repo_path},
};
use pontia_core::error::{Error, Result};
use serde::Serialize;

/// Commits returned per page of history.
const COMMIT_PAGE_SIZE: usize = 50;
/// Field separator in `--format` output; it cannot occur in names or subjects git prints.
const FIELD: char = '\x1f';
/// The ref shown for a detached HEAD.
const DETACHED_HEAD: &str = "HEAD";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitBranchView {
    /// Short name, such as `main` or `origin/main`.
    pub name: String,
    /// Full ref name, such as `refs/heads/main`.
    #[serde(rename = "ref")]
    pub ref_name: String,
    pub remote: bool,
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitBranchesView {
    /// The checked-out branch ref, `HEAD` when detached, or `None` before the first commit.
    pub head: Option<String>,
    pub branches: Vec<GitBranchView>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitRefView {
    pub name: String,
    pub kind: GitRefKind,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GitRefKind {
    Head,
    Branch,
    Remote,
    Tag,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitSummaryView {
    pub refs: Vec<GitCommitRefView>,
    pub sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub authored_at: String,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed: Option<bool>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitsView {
    pub commits: Vec<GitCommitSummaryView>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitFileView {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_path: Option<String>,
    /// One of `M`, `A`, `D`, `R`, `C` or `T`.
    pub status: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitView {
    pub sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub committer_name: String,
    pub committed_at: String,
    pub subject: String,
    /// The message after its first paragraph, which forms the subject.
    pub body: String,
    /// Files changed against the first parent; a root commit lists every file it adds.
    pub files: Vec<GitCommitFileView>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GitCommitDiffView {
    pub sha: String,
    pub path: String,
    pub binary: bool,
    pub hunks: Vec<DiffHunkView>,
    pub truncated: bool,
}

pub(crate) async fn branches(command: &GitCommand) -> Result<(Option<String>, Vec<GitBranchView>)> {
    let head = head_ref(command).await?;
    let output = command
        .run_text(&[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%1f%(symref)",
            "refs/heads",
            "refs/remotes",
        ])
        .await?;
    let branches = output
        .lines()
        .filter_map(|line| {
            let (ref_name, symref) = line.split_once(FIELD)?;
            // `origin/HEAD` points at another remote branch and is not a branch itself.
            if !symref.is_empty() {
                return None;
            }
            let (name, remote) = if let Some(name) = ref_name.strip_prefix("refs/heads/") {
                (name, false)
            } else {
                (ref_name.strip_prefix("refs/remotes/")?, true)
            };
            Some(GitBranchView {
                name: name.to_string(),
                ref_name: ref_name.to_string(),
                remote,
                current: head.as_deref() == Some(ref_name),
            })
        })
        .collect();
    Ok((head, branches))
}

/// The checked-out branch, `HEAD` when detached, or `None` while HEAD has no commit.
async fn head_ref(command: &GitCommand) -> Result<Option<String>> {
    let commit = command
        .run(
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            4096,
            true,
        )
        .await?;
    if commit.stdout.is_empty() {
        return Ok(None);
    }
    let symbolic = command
        .run(&["symbolic-ref", "--quiet", "HEAD"], 4096, true)
        .await?;
    let name = String::from_utf8_lossy(&symbolic.stdout).trim().to_string();
    Ok(Some(if name.is_empty() {
        DETACHED_HEAD.to_string()
    } else {
        name
    }))
}

pub(crate) async fn commits(
    command: &GitCommand,
    ref_name: &str,
    skip: usize,
    branch: Option<&str>,
) -> Result<GitCommitsView> {
    validate_ref(ref_name)?;
    if let Some(branch) = branch {
        validate_ref(branch)?;
    }
    let count = format!("--max-count={}", COMMIT_PAGE_SIZE + 1);
    let skip = format!("--skip={skip}");
    let output = command
        .run_text(&[
            "log",
            "-z",
            "--date-order",
            &count,
            &skip,
            "--no-color",
            "--decorate=full",
            "--decorate-refs=HEAD",
            "--decorate-refs=refs/heads/*",
            "--decorate-refs=refs/remotes/*",
            "--decorate-refs=refs/tags/*",
            "--format=%H%x1f%P%x1f%an%x1f%aI%x1f%D%x1f%s",
            "--end-of-options",
            ref_name,
            "--",
        ])
        .await
        .map_err(|error| match error {
            Error::Domain(message)
                if message.contains("bad revision") || message.contains("bad object") =>
            {
                Error::NotFound(format!("ref {ref_name} not found"))
            }
            error => error,
        })?;
    let mut commits = output
        .split('\0')
        .filter(|record| !record.is_empty())
        .map(|record| {
            let fields = record.splitn(6, FIELD).collect::<Vec<_>>();
            let [sha, parents, author_name, authored_at, decorations, subject] = fields[..] else {
                return Err(Error::Domain(format!(
                    "unexpected git log record: {record}"
                )));
            };
            Ok(GitCommitSummaryView {
                refs: parse_refs(decorations),
                sha: sha.to_string(),
                parents: split_parents(parents),
                author_name: author_name.to_string(),
                authored_at: authored_at.to_string(),
                subject: subject.to_string(),
                pushed: None,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let has_more = commits.len() > COMMIT_PAGE_SIZE;
    commits.truncate(COMMIT_PAGE_SIZE);
    mark_pushed(command, branch.unwrap_or(ref_name), &mut commits).await?;
    Ok(GitCommitsView { commits, has_more })
}

fn parse_refs(decorations: &str) -> Vec<GitCommitRefView> {
    decorations
        .split(", ")
        .filter_map(|entry| {
            let (kind, name) = if let Some(name) = entry.strip_prefix("HEAD -> refs/heads/") {
                (GitRefKind::Head, name)
            } else if let Some(name) = entry.strip_prefix("refs/heads/") {
                (GitRefKind::Branch, name)
            } else if let Some(name) = entry.strip_prefix("refs/remotes/") {
                if name
                    .split_once('/')
                    .is_some_and(|(_, branch)| branch == "HEAD")
                {
                    return None;
                }
                (GitRefKind::Remote, name)
            } else {
                (GitRefKind::Tag, entry.strip_prefix("tag: refs/tags/")?)
            };
            Some(GitCommitRefView {
                kind,
                name: name.to_string(),
            })
        })
        .collect()
}

async fn mark_pushed(
    command: &GitCommand,
    branch: &str,
    commits: &mut [GitCommitSummaryView],
) -> Result<()> {
    if commits.is_empty() {
        return Ok(());
    }
    let upstream = if let Some(name) = branch.strip_prefix("refs/heads/") {
        format!("{name}@{{upstream}}")
    } else if branch == DETACHED_HEAD {
        "HEAD@{upstream}".to_string()
    } else if branch.starts_with("refs/remotes/") {
        branch.to_string()
    } else {
        return Ok(());
    };
    let upstream = command
        .run(
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &upstream,
            ],
            128,
            true,
        )
        .await?;
    if upstream.stdout.is_empty() {
        return Ok(());
    }
    let exclude = format!("^{}", String::from_utf8_lossy(&upstream.stdout).trim());
    let mut args = vec!["rev-list", "--end-of-options", &exclude];
    args.extend(commits.iter().map(|commit| commit.sha.as_str()));
    args.push("--");
    let output = command.run_text(&args).await?;
    let unpushed: std::collections::HashSet<_> = output.lines().collect();
    for commit in commits {
        commit.pushed = Some(!unpushed.contains(commit.sha.as_str()));
    }
    Ok(())
}

pub(crate) async fn commit(command: &GitCommand, sha: &str) -> Result<GitCommitView> {
    validate_sha(sha)?;
    let object = format!("{sha}^{{commit}}");
    let header = command
        .run_text(&[
            "show",
            "--no-patch",
            "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%cn%x1f%cI%x1f%s%x1f%b",
            "--end-of-options",
            &object,
        ])
        .await
        .map_err(|error| commit_not_found(error, sha))?;
    let fields = header.splitn(9, FIELD).collect::<Vec<_>>();
    let [
        sha,
        parents,
        author_name,
        author_email,
        authored_at,
        committer_name,
        committed_at,
        subject,
        body,
    ] = fields[..]
    else {
        return Err(Error::Domain(format!(
            "unexpected git show output for {sha}"
        )));
    };

    let tree_args = |format: &'static str| {
        [
            "diff-tree",
            "-r",
            "-z",
            "-M",
            "--root",
            "--diff-merges=first-parent",
            "--no-commit-id",
            "--no-ext-diff",
            "--no-textconv",
            format,
            "--end-of-options",
            sha,
        ]
    };
    let names = command.run_text(&tree_args("--name-status")).await?;
    let numstat = command.run_text(&tree_args("--numstat")).await?;
    let mut files = parse_name_status(&names)?;
    let total = files.len();
    files.truncate(MAX_CHANGED_FILES);
    let stats = parse_numstat(&numstat);
    for file in &mut files {
        match stats.get(&file.path) {
            Some(Numstat::Text(additions, deletions)) => {
                file.additions = Some(*additions);
                file.deletions = Some(*deletions);
            }
            Some(Numstat::Binary) => file.binary = true,
            None => {}
        }
    }
    Ok(GitCommitView {
        sha: sha.to_string(),
        parents: split_parents(parents),
        author_name: author_name.to_string(),
        author_email: author_email.to_string(),
        authored_at: authored_at.to_string(),
        committer_name: committer_name.to_string(),
        committed_at: committed_at.to_string(),
        subject: subject.trim().to_string(),
        body: body.trim().to_string(),
        truncated: total > files.len(),
        files,
        total,
    })
}

pub(crate) async fn commit_diff(
    command: &GitCommand,
    sha: &str,
    path: &str,
    orig_path: Option<&str>,
) -> Result<GitCommitDiffView> {
    validate_sha(sha)?;
    validate_repo_path(path)?;
    if let Some(orig_path) = orig_path {
        validate_repo_path(orig_path)?;
    }
    let object = format!("{sha}^{{commit}}");
    let mut args = vec![
        "diff-tree",
        "-p",
        "-M",
        "--root",
        "--diff-merges=first-parent",
        "--no-commit-id",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--end-of-options",
        &object,
        "--",
    ];
    args.extend(orig_path);
    args.push(path);
    let output = command
        .run(&args, MAX_DIFF_BYTES, false)
        .await
        .map_err(|error| commit_not_found(error, sha))?;
    let mut diff = parse_unified_diff(&String::from_utf8_lossy(&output.stdout));
    diff.truncated |= output.truncated;
    Ok(GitCommitDiffView {
        sha: sha.to_string(),
        path: path.to_string(),
        binary: diff.binary,
        hunks: diff.hunks,
        truncated: diff.truncated,
    })
}

fn commit_not_found(error: Error, sha: &str) -> Error {
    match error {
        Error::Domain(message)
            if message.contains("bad revision")
                || message.contains("bad object")
                || message.contains("unknown revision")
                || message.contains("ambiguous argument") =>
        {
            Error::NotFound(format!("commit {sha} not found"))
        }
        error => error,
    }
}

fn split_parents(parents: &str) -> Vec<String> {
    parents.split_whitespace().map(str::to_string).collect()
}

/// Accepts the detached HEAD, a full branch or remote-tracking ref name, or a full commit name
/// (later pages of history start from the tip the first page read).
fn validate_ref(ref_name: &str) -> Result<()> {
    if validate_sha(ref_name).is_ok() {
        return Ok(());
    }
    let branch = ref_name
        .strip_prefix("refs/heads/")
        .or_else(|| ref_name.strip_prefix("refs/remotes/"));
    let valid = ref_name == DETACHED_HEAD
        || branch.is_some_and(|name| {
            !name.is_empty()
                && !name.contains("..")
                && !name.contains("@{")
                && !name
                    .chars()
                    .any(|c| c.is_ascii_control() || " ~^:?*[\\".contains(c))
        });
    if valid {
        Ok(())
    } else {
        Err(Error::Domain(format!("invalid ref: {ref_name:?}")))
    }
}

/// Accepts a full SHA-1 or SHA-256 object name.
fn validate_sha(sha: &str) -> Result<()> {
    if matches!(sha.len(), 40 | 64) && sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(Error::Domain(format!("invalid commit: {sha:?}")))
    }
}

/// Parses `git diff-tree --name-status -z`. Renames and copies carry a score and two paths.
fn parse_name_status(output: &str) -> Result<Vec<GitCommitFileView>> {
    let mut files = Vec::new();
    let mut fields = output.split('\0').filter(|field| !field.is_empty());
    while let Some(status) = fields.next() {
        let invalid = || Error::Domain(format!("unexpected git diff-tree record: {status}"));
        let code = status.chars().next().ok_or_else(invalid)?;
        let first = fields.next().ok_or_else(invalid)?;
        let (path, orig_path) = if matches!(code, 'R' | 'C') {
            (fields.next().ok_or_else(invalid)?, Some(first))
        } else {
            (first, None)
        };
        files.push(GitCommitFileView {
            path: path.to_string(),
            orig_path: orig_path.map(str::to_string),
            status: code.to_string(),
            additions: None,
            deletions: None,
            binary: false,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn history_distinguishes_colliding_names_and_omits_symbolic_remote_head() {
        let repo = tempfile::tempdir().unwrap();
        let command = GitCommand::new(repo.path()).await.unwrap();
        for args in [
            &["init", "-q", "-b", "release"][..],
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--allow-empty",
                "-qm",
                "Initial",
            ],
            &["branch", "topic,one", "HEAD"],
            &["tag", "release", "HEAD"],
            &["update-ref", "refs/remotes/origin/release", "HEAD"],
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/release",
            ],
        ] {
            command.run_text(args).await.unwrap();
        }
        let page = commits(&command, "HEAD", 0, None).await.unwrap();
        let refs = &page.commits[0].refs;
        assert_eq!(refs.len(), 4);
        for (kind, name) in [
            (GitRefKind::Head, "release"),
            (GitRefKind::Tag, "release"),
            (GitRefKind::Remote, "origin/release"),
            (GitRefKind::Branch, "topic,one"),
        ] {
            assert!(
                refs.contains(&GitCommitRefView {
                    kind,
                    name: name.into()
                }),
                "{refs:?}"
            );
        }
    }

    #[test]
    fn parses_name_status_with_renames() {
        let files = parse_name_status("M\0src/lib.rs\0R087\0old name.rs\0new name.rs\0A\0b\0")
            .expect("parse");
        let summary = files
            .iter()
            .map(|file| {
                (
                    file.status.as_str(),
                    file.path.as_str(),
                    file.orig_path.as_deref(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            vec![
                ("M", "src/lib.rs", None),
                ("R", "new name.rs", Some("old name.rs")),
                ("A", "b", None),
            ]
        );
    }

    #[test]
    fn accepts_only_branch_refs_and_full_object_names() {
        for valid in ["HEAD", "refs/heads/main", "refs/remotes/origin/feature/x"] {
            validate_ref(valid).expect(valid);
        }
        for invalid in [
            "",
            "main",
            "--all",
            "refs/heads/",
            "refs/tags/v1",
            "refs/heads/a..b",
            "refs/heads/main@{1}",
            "refs/heads/main~1",
            "refs/heads/a b",
            "HEAD^",
        ] {
            assert!(validate_ref(invalid).is_err(), "{invalid:?}");
        }
        validate_ref(&"a".repeat(40)).expect("commit");
        validate_sha(&"a".repeat(40)).expect("sha-1");
        validate_sha(&"0".repeat(64)).expect("sha-256");
        for invalid in ["abc123", "--all", &"g".repeat(40), &"a".repeat(41)] {
            assert!(validate_sha(invalid).is_err(), "{invalid:?}");
        }
    }
}
