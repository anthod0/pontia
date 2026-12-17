use super::*;
use reqwest::Url;
use std::time::Duration;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestRequest {
    pub redirect_url: String,
    pub setup_url: String,
    pub org: Option<String>,
    pub app_name: Option<String>,
}
#[derive(Serialize)]
pub struct ManifestSession {
    pub state: String,
    pub action_url: String,
    pub manifest: Value,
}
#[derive(Deserialize)]
struct Conversion {
    id: i64,
    slug: String,
    name: String,
    owner: Owner,
    html_url: String,
    webhook_secret: String,
    pem: String,
}
#[derive(Deserialize)]
struct Owner {
    login: String,
    #[serde(rename = "type")]
    kind: String,
}

fn callback(raw: &str, port: u16, origin: &str) -> Result<Url> {
    let invalid = || Error::Domain("invalid GitHub callback URL".into());
    let url = Url::parse(raw).map_err(|_| invalid())?;
    let path = url.path();
    let local = url.scheme() == "http"
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        && url.port_or_known_default() == Some(port)
        && path == "/dashboard/triggers/new";
    let remote = url.scheme() == "https"
        && url.origin().ascii_serialization() == origin.trim_end_matches('/')
        && (path == "/triggers/new"
            || path
                .strip_suffix("/triggers/new")
                .and_then(|s| s.strip_prefix('/'))
                .is_some_and(|s| !s.is_empty() && !s.contains(['/', '%'])));
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !(local || remote)
    {
        return Err(invalid());
    }
    Ok(url)
}
fn app_host() -> String {
    hostname::get()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(20)
        .collect()
}
fn app_name(host: &str) -> String {
    format!("pontia-{host}-{:04x}", Uuid::now_v7().as_u128() as u16)
}
impl TriggerService {
    pub async fn prepare_github_manifest(
        &self,
        r: ManifestRequest,
        bound_port: u16,
        dashboard_origin: &str,
    ) -> Result<ManifestSession> {
        let redirect = callback(&r.redirect_url, bound_port, dashboard_origin)?;
        let mut setup = callback(&r.setup_url, bound_port, dashboard_origin)?;
        if redirect.origin() != setup.origin() {
            return Err(Error::Domain(
                "GitHub callbacks must share an origin".into(),
            ));
        }
        let path = match r.org {
            None => "settings".into(),
            Some(org)
                if (1..=39).contains(&org.len())
                    && !org.starts_with('-')
                    && !org.ends_with('-')
                    && org.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') =>
            {
                format!("organizations/{org}/settings")
            }
            _ => return Err(Error::Domain("invalid GitHub organization".into())),
        };
        let host = app_host();
        let name = r.app_name.unwrap_or_else(|| app_name(&host));
        if name.trim().is_empty() || name.chars().count() > 34 {
            return Err(Error::Domain("invalid GitHub app name".into()));
        }
        if !self.remote_ready() {
            return Err(Error::Conflict {
                code: "remote_access_required",
                message: "register this device for remote access".into(),
            });
        }
        self.github_store()?;
        let mut random = [0; 32];
        getrandom::fill(&mut random)
            .map_err(|_| Error::Unavailable("random generator unavailable".into()))?;
        let state = hex::encode(random);
        let hook = Uuid::now_v7();
        setup
            .query_pairs_mut()
            .append_pair("app", &format!("ghapp_{hook}"));
        let now = Timestamp::now();
        let expired = sqlx::query_as::<_, (String, Option<String>)>(
            "DELETE FROM github_manifest_sessions WHERE expires_at<?
             RETURNING hook_id, completed_app_record_id",
        )
        .bind(stamp(now))
        .fetch_all(&self.db)
        .await?;
        for (id, completed) in expired {
            if completed.is_none() {
                self.remove_route(&id).await;
            }
        }
        let route = self
            .with_new_route(hook, async |route| {
                sqlx::query(
                    "INSERT INTO github_manifest_sessions(state, hook_id, hook_url, redirect_url, expires_at)
                         VALUES(?, ?, ?, ?, ?)",
                )
                .bind(&state)
                .bind(hook.to_string())
                .bind(&route)
                .bind(&r.redirect_url)
                .bind(stamp(now + Duration::from_secs(3600)))
                .execute(&self.db)
                .await?;
                Ok(route)
            })
            .await?;
        let description = if host.is_empty() {
            "Delivers GitHub webhook events to Pontia triggers.".to_owned()
        } else {
            format!("Delivers GitHub events to Pontia triggers on {host}.")
        };
        Ok(ManifestSession {
            action_url: format!("https://github.com/{path}/apps/new?state={state}"),
            state,
            manifest: json!({
                "name": name,
                "description": description,
                "url": "https://pontia.dev",
                "hook_attributes": {"url":route,"active":true},
                "redirect_url": r.redirect_url,
                "setup_url": setup.as_str(),
                "setup_on_update": true,
                "public": false,
                "default_permissions": {
                    "metadata":"read", "issues":"read", "pull_requests":"read",
                    "contents":"read", "actions":"read"
                },
                "default_events": [
                    "issues", "issue_comment", "pull_request", "pull_request_review",
                    "release", "workflow_run", "push"
                ]
            }),
        })
    }
    pub async fn complete_github_manifest(&self, state: &str, code: &str) -> Result<GithubApp> {
        self.convert_manifest(state, code, "https://api.github.com")
            .await
    }
    pub(super) async fn convert_manifest(
        &self,
        state: &str,
        code: &str,
        api: &str,
    ) -> Result<GithubApp> {
        if !(1..=128).contains(&code.len())
            || !code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(Error::Domain("invalid GitHub code".into()));
        }
        let invalid = || Error::Domain("invalid or expired GitHub manifest session".into());
        let _guard = self.runtime.lock(state).lock_owned().await;
        let (hook, completed) = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT hook_id,completed_app_record_id FROM github_manifest_sessions
             WHERE state=? AND expires_at>?",
        )
        .bind(state)
        .bind(stamp(Timestamp::now()))
        .fetch_optional(&self.db)
        .await?
        .ok_or_else(invalid)?;
        if let Some(id) = completed {
            return self.github_app(&id).await;
        }
        let store = self.github_store()?;
        let failed = || Error::Unavailable("GitHub manifest conversion failed".into());
        let response = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| failed())?
            .post(format!("{api}/app-manifests/{code}/conversions"))
            .header(
                "User-Agent",
                format!("pontiad/{}", pontia_version::version()),
            )
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| failed())?;
        if response.status() != reqwest::StatusCode::CREATED {
            return Err(failed());
        }
        let app: Conversion = response.json().await.map_err(|_| failed())?;
        let id = format!("ghapp_{hook}");
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let inserted = sqlx::query(
            "INSERT INTO github_apps(app_record_id, github_app_id, slug, name, owner_login,
             owner_type, html_url, secret_name, hook_id, hook_url)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?1, hook_id, hook_url
             FROM github_manifest_sessions
             WHERE state=?8
             AND expires_at>?9
             AND completed_app_record_id IS NULL",
        )
        .bind(&id)
        .bind(app.id)
        .bind(app.slug)
        .bind(app.name)
        .bind(app.owner.login)
        .bind(app.owner.kind)
        .bind(app.html_url)
        .bind(state)
        .bind(stamp(Timestamp::now()))
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(invalid());
        }
        sqlx::query("UPDATE github_manifest_sessions SET completed_app_record_id=? WHERE state=?")
            .bind(&id)
            .bind(state)
            .execute(&mut *tx)
            .await?;
        store.import(&id, app.webhook_secret.as_bytes())?;
        let key = format!("{id}.pem");
        if let Err(e) = store.import(&key, app.pem.as_bytes()) {
            store.remove(&id)?;
            return Err(e);
        }
        if let Err(e) = tx.commit().await {
            store.remove(&key)?;
            store.remove(&id)?;
            return Err(e.into());
        }
        self.github_app(&id).await
    }
}
