use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::{Value, json};

use pontia_core::error::Error;

#[derive(Debug, Serialize)]
pub struct ApiResponse<T: Serialize> {
    data: Option<T>,
    meta: Value,
    error: Option<ApiErrorBody>,
}

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    code: &'static str,
    message: String,
}

pub(super) fn ok(data: Value) -> Json<ApiResponse<Value>> {
    ok_with_meta(data, json!({}))
}

pub(super) fn ok_with_meta(data: Value, meta: Value) -> Json<ApiResponse<Value>> {
    Json(ApiResponse {
        data: Some(data),
        meta,
        error: None,
    })
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    meta: Value,
}

impl ApiError {
    pub(super) fn invalid_request(message: impl Into<String>) -> Self {
        Self::custom(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    pub(super) fn authentication_failed(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "authentication_failed",
            message: message.into(),
            meta: json!({}),
        }
    }

    pub(super) fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "not_found",
            message: message.into(),
            meta: json!({}),
        }
    }

    fn state_conflict(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "state_conflict",
            message: message.into(),
            meta: json!({}),
        }
    }

    pub(crate) fn custom(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            meta: json!({}),
        }
    }

    pub(super) fn custom_with_meta(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
        meta: Value,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            meta,
        }
    }
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        match error {
            Error::StateConflict(message) => Self::state_conflict(message),
            Error::Conflict { code, message } => Self {
                status: StatusCode::CONFLICT,
                code,
                message,
                meta: json!({}),
            },
            Error::Unsupported(message) => {
                Self::custom(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", message)
            }
            Error::Unavailable(message) => {
                Self::custom(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
            }
            Error::ControlUnknown(message) => Self {
                status: StatusCode::SERVICE_UNAVAILABLE,
                code: "control_unknown",
                message,
                meta: json!({}),
            },
            Error::NotFound(message) => Self::not_found(message),
            Error::Domain(message) => Self {
                status: StatusCode::BAD_REQUEST,
                code: "invalid_request",
                message,
                meta: json!({}),
            },
            other => Self {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                code: "internal_error",
                message: other.to_string(),
                meta: json!({}),
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(ApiResponse::<Value> {
            data: None,
            meta: self.meta,
            error: Some(ApiErrorBody {
                code: self.code,
                message: self.message,
            }),
        });
        (self.status, body).into_response()
    }
}
