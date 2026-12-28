use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

#[derive(Deserialize, Serialize)]
pub struct GithubOrg {
    pub login: String,
}

pub async fn github_orgs(gh: impl AsRef<OsStr>) -> Vec<GithubOrg> {
    let output = Command::new(gh)
        .args([
            "api",
            "--hostname",
            "github.com",
            "user/orgs?per_page=100",
            "--paginate",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(output)) = timeout(Duration::from_secs(5), output).await else {
        return vec![];
    };
    if !output.status.success() {
        return vec![];
    }
    // gh emits a separate JSON array for each page.
    let mut orgs = vec![];
    for page in serde_json::Deserializer::from_slice(&output.stdout).into_iter::<Vec<GithubOrg>>() {
        let Ok(page) = page else { return vec![] };
        orgs.extend(page);
    }
    orgs
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{fs, os::unix::fs::PermissionsExt};

    async fn with_gh(script: &str) -> Vec<GithubOrg> {
        let root = tempfile::tempdir().unwrap();
        let gh = root.path().join("gh");
        fs::write(&gh, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
        github_orgs(gh).await
    }

    #[tokio::test]
    async fn collects_only_logins_across_pages() {
        let orgs = with_gh(
            r#"
            [ "$*" = "api --hostname github.com user/orgs?per_page=100 --paginate" ] || exit 1
            echo '[{"login":"octo","id":1}]'
            echo '[{"login":"acme"}]'
        "#,
        )
        .await;
        assert_eq!(
            serde_json::to_value(orgs).unwrap(),
            serde_json::json!([{"login":"octo"},{"login":"acme"}])
        );
    }

    #[tokio::test]
    async fn unavailable_failed_or_invalid_cli_returns_no_suggestions() {
        let root = tempfile::tempdir().unwrap();
        assert!(github_orgs(root.path().join("gh")).await.is_empty());
        assert!(
            with_gh(r#"echo '[{"login":"partial"}]'; exit 1"#)
                .await
                .is_empty()
        );
        assert!(with_gh("echo invalid").await.is_empty());
    }

    #[tokio::test]
    async fn slow_cli_returns_no_suggestions() {
        assert!(
            timeout(Duration::from_secs(8), with_gh("exec sleep 30"))
                .await
                .unwrap()
                .is_empty()
        );
    }
}
