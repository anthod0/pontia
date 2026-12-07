use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::Response,
};
use pontia_application::AppState;
use subtle::ConstantTimeEq;

use super::response::ApiError;

#[derive(Clone)]
pub enum Principal {
    LocalAdmin,
    Session(String),
}

pub(crate) fn forbidden() -> ApiError {
    ApiError::custom(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Session is not authorized for this operation",
    )
}

pub(super) async fn principal(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Principal, ApiError> {
    let invalid = || ApiError::authentication_failed("missing or invalid bearer token");
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty())
        .ok_or_else(invalid)?;
    if token.starts_with("pst_v1_") {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT session_id, session_token FROM sessions WHERE session_token=?")
                .bind(token)
                .fetch_optional(&state.db())
                .await
                .map_err(pontia_core::Error::from)?;
        if let Some((session, expected)) = row
            && bool::from(expected.as_bytes().ct_eq(token.as_bytes()))
        {
            return Ok(Principal::Session(session));
        }
    }
    if state
        .external_api_token()
        .is_some_and(|expected| bool::from(expected.as_bytes().ct_eq(token.as_bytes())))
    {
        return Ok(Principal::LocalAdmin);
    }
    Err(invalid())
}

pub(crate) async fn authenticate_local(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let caller = principal(&state, request.headers()).await?;
    request.extensions_mut().insert(caller);
    Ok(next.run(request).await)
}

pub(crate) async fn authenticate_admin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    match principal(&state, request.headers()).await? {
        Principal::LocalAdmin => Ok(next.run(request).await),
        Principal::Session(_) => Err(forbidden()),
    }
}

pub(crate) async fn authenticate(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if request
        .extensions()
        .get::<crate::e2e::AuthenticatedE2eRequest>()
        .is_some()
    {
        return Ok(next.run(request).await);
    }
    authenticate_admin(State(state), request, next).await
}
