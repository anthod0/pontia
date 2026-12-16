use super::*;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use reqwest::{Client, RequestBuilder, header::LINK};
use std::time::Duration;

#[derive(Deserialize)]
struct App {
    events: Vec<String>,
}
#[derive(Deserialize)]
struct Installation {
    id: u64,
}
#[derive(Deserialize)]
struct Token {
    token: String,
}
#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}
#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

fn failed() -> Error {
    Error::Unavailable(
        "Could not refresh GitHub App permissions. Check connectivity and app access, then retry."
            .into(),
    )
}

async fn request<T: serde::de::DeserializeOwned>(request: RequestBuilder) -> Result<(T, bool)> {
    let response = request
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|_| failed())?;
    if !response.status().is_success() {
        return Err(failed());
    }
    // Keep credentials on the configured origin even when GitHub supplies pagination URLs.
    let more = response
        .headers()
        .get_all(LINK)
        .iter()
        .any(|link| link.to_str().is_ok_and(|s| s.contains("rel=\"next\"")));
    Ok((response.json().await.map_err(|_| failed())?, more))
}

async fn fetch(api: &str, jwt: &str) -> Result<(Vec<String>, Installations)> {
    let client = Client::builder()
        .user_agent(format!("pontiad/{}", pontia_version::version()))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| failed())?;
    let (app, _) = request::<App>(client.get(format!("{api}/app")).bearer_auth(jwt)).await?;
    let mut access = Installations::new();
    for page in 1.. {
        let (installations, more) = request::<Vec<Installation>>(
            client
                .get(format!("{api}/app/installations?per_page=100&page={page}"))
                .bearer_auth(jwt),
        )
        .await?;
        for installation in installations {
            let (token, _) = request::<Token>(
                client
                    .post(format!(
                        "{api}/app/installations/{}/access_tokens",
                        installation.id
                    ))
                    .bearer_auth(jwt),
            )
            .await?;
            let repos = access.entry(installation.id).or_default();
            for page in 1.. {
                let (batch, more) = request::<Repositories>(
                    client
                        .get(format!(
                            "{api}/installation/repositories?per_page=100&page={page}"
                        ))
                        .bearer_auth(&token.token),
                )
                .await?;
                repos.extend(batch.repositories.into_iter().map(|repo| repo.full_name));
                if !more {
                    break;
                }
            }
        }
        if !more {
            break;
        }
    }
    Ok((app.events, access))
}

impl TriggerService {
    pub async fn refresh_github_app(&self, id: &str) -> Result<GithubApp> {
        self.refresh_from(id, "https://api.github.com").await
    }
    pub(super) async fn refresh_from(&self, id: &str, api: &str) -> Result<GithubApp> {
        let (app_id, name, revision) = sqlx::query_as::<_, (i64, String, String)>(
            "SELECT github_app_id,secret_name,updated_at FROM github_apps WHERE app_record_id=?",
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await?
        .ok_or_else(|| Error::NotFound(id.into()))?;
        let pem = self
            .github_store()?
            .read_secret(&format!("{name}.pem"))
            .map_err(|_| failed())?;
        let key = EncodingKey::from_rsa_pem(&pem).map_err(|_| failed())?;
        let now = Timestamp::now().as_second();
        let jwt = encode(
            &Header::new(Algorithm::RS256),
            &json!({"iat":now-60,"exp":now+480,"iss":app_id.to_string()}),
            &key,
        )
        .map_err(|_| failed())?;
        let (events, installations) =
            tokio::time::timeout(Duration::from_secs(30), fetch(api, &jwt))
                .await
                .map_err(|_| failed())??;
        // Do not block webhook delivery on GitHub or overwrite a newer installation update.
        let _guard = self.runtime.lock(id).lock_owned().await;
        let result = sqlx::query(
            "UPDATE github_apps SET subscribed_events=?, installations=?, updated_at=?
             WHERE app_record_id=? AND updated_at=?",
        )
        .bind(Json(events))
        .bind(Json(installations))
        .bind(stamp(Timestamp::now()))
        .bind(id)
        .bind(revision)
        .execute(&self.db)
        .await?;
        if result.rows_affected() == 0 {
            return Err(failed());
        }
        self.github_app(id).await
    }
}
