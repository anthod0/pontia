use super::*;
use axum::routing::delete;
use pontia_trigger::source::github::{GithubApp, ManifestRequest, UnlinkError};

pub(super) fn management(bound_port: u16) -> Router {
    Router::new()
        .route(
            "/triggers/github/manifest-sessions",
            post(prepare).layer(Extension(bound_port)),
        )
        .route(
            "/triggers/github/manifest-sessions/complete",
            post(complete),
        )
        .route("/triggers/github/apps/{app_id}/refresh", post(refresh))
        .route("/triggers/github/apps/{app_id}/renew", post(renew))
        .route("/triggers/github/apps/{app_id}/rotate", post(rotate))
        .route("/triggers/github/apps/{app_id}/secret", post(secret))
        .route("/triggers/github/apps/{app_id}", delete(unlink))
}

fn view(api: &Api, app: GithubApp) -> Result<Value, ApiError> {
    let route = &app.webhook;
    let status = api.service.token_status(route)?;
    let mut data = json!({
        "app_record_id":app.app_record_id, "slug":app.slug, "name":app.name,
        "installed_repos":app.installed_repos(),
    });
    if api.dashboard {
        data["subscribed_events"] = json!(app.subscribed_events.as_deref());
        data["owner_login"] = json!(app.owner_login);
        data["owner_type"] = json!(app.owner_type);
        data["html_url"] = json!(app.html_url);
        data["install_url"] = json!(app.install_url());
        data["settings_url"] = json!(app.settings_url());
        data["installation_count"] = json!(app.installation_count());
        data["webhook"] = json!({
            "token_status":status, "token_expires_at":route.token_expires_at,
            "last_received_at":route.last_received_at, "last_ping_at":route.last_ping_at,
            "last_auth_error":route.last_auth_error, "trigger_count":app.trigger_count,
        });
    } else {
        data["token_status"] = json!(status);
    }
    Ok(data)
}

pub(super) async fn apps(Extension(api): Extension<Api>) -> Reply {
    let apps = api
        .service
        .github_apps()
        .await?
        .into_iter()
        .map(|app| view(&api, app))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ok(Value::Array(apps)))
}

async fn prepare(
    Extension(api): Extension<Api>,
    Extension(port): Extension<u16>,
    input: Body<ManifestRequest>,
) -> Reply {
    let session = api
        .service
        .prepare_github_manifest(body(input)?, port, "https://app.pontia.dev")
        .await?;
    Ok(ok(json!(session)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    state: String,
    code: String,
}

async fn complete(Extension(api): Extension<Api>, input: Body<Callback>) -> Reply {
    let Json(callback) =
        input.map_err(|_| ApiError::invalid_request("expected GitHub state and code"))?;
    let app = api
        .service
        .complete_github_manifest(&callback.state, &callback.code)
        .await?;
    Ok(ok(view(&api, app)?))
}

async fn refresh(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    let app = api.service.refresh_github_app(&id).await?;
    Ok(ok(view(&api, app)?))
}

async fn renew(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    sign(api, id, false).await
}

async fn rotate(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    sign(api, id, true).await
}

async fn sign(api: Api, id: String, rotate: bool) -> Reply {
    let url = api.service.renew_github_route(&id, rotate).await?;
    let mut data = view(&api, api.service.github_app(&id).await?)?;
    data["webhook"]["hook_url"] = json!(url);
    Ok(ok(data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    value: String,
}

async fn secret(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    input: Body<Replacement>,
) -> Reply {
    let Json(secret) =
        input.map_err(|_| ApiError::invalid_request("expected GitHub webhook secret"))?;
    api.service
        .replace_github_secret(&id, secret.value.as_bytes())
        .await?;
    Ok(ok(Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unlink {
    #[serde(default)]
    force: bool,
}

async fn unlink(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    Query(q): Query<Unlink>,
) -> Reply {
    match api.service.unlink_github_app(&id, q.force).await {
        Ok(()) => Ok(ok(Value::Null)),
        Err(UnlinkError::Other(e)) => Err(e.into()),
        Err(UnlinkError::AppInUse { trigger_count }) => Err(ApiError::custom_with_meta(
            StatusCode::CONFLICT,
            "app_in_use",
            format!("{trigger_count} triggers reference this GitHub App"),
            json!({"trigger_count":trigger_count}),
        )),
    }
}
