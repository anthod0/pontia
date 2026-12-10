use pontia_core::domain::{FailureCategory, FailureInfo};
use serde_json::Value;

pub(crate) fn failure_info(error: &Value) -> FailureInfo {
    let data = &error["data"];
    let name = error["type"].as_str().or_else(|| error["name"].as_str());
    let status = error["status"]
        .as_u64()
        .or_else(|| error["statusCode"].as_u64())
        .or_else(|| data["statusCode"].as_u64());
    let message = error
        .as_str()
        .or_else(|| error["message"].as_str())
        .or_else(|| data["message"].as_str())
        .filter(|message| !message.trim().is_empty())
        .or(name)
        .unwrap_or("OpenCode reported an error");
    let mut info = FailureInfo::from_message(message);
    info.category = match name {
        Some("provider.auth" | "ProviderAuthError") => FailureCategory::Auth,
        Some(
            "provider.rate-limit"
            | "provider.quota"
            | "provider.budget-limit"
            | "provider.free-limit"
            | "provider.model-budget-limit"
            | "provider.go-limit"
            | "provider.chatgpt-limit"
            | "provider.chatgpt-workspace-limit",
        ) => FailureCategory::Quota,
        Some("provider.transport" | "provider.timeout") => FailureCategory::Network,
        Some(
            "provider.no-route"
            | "provider.invalid-request"
            | "provider.content-filter"
            | "ContextOverflowError",
        ) => FailureCategory::Model,
        _ => match status {
            Some(401 | 403) => FailureCategory::Auth,
            Some(429) => FailureCategory::Quota,
            Some(408 | 500..=599) => FailureCategory::Network,
            _ => info.category,
        },
    };
    let code = error.get("code").or_else(|| data.get("code"));
    info.code = code
        .and_then(|code| match code {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .or_else(|| name.map(str::to_owned))
        .or_else(|| status.map(|s| s.to_string()));
    info.retryable = data["isRetryable"]
        .as_bool()
        .or_else(|| error["isRetryable"].as_bool())
        .unwrap_or(
            info.category == FailureCategory::Network
                || status == Some(429)
                || error["retryAfterMs"].is_number(),
        );
    if error.is_object() {
        let mut detail = error.to_string();
        detail.truncate(detail.floor_char_boundary(detail.len().min(8192)));
        info.detail = Some(detail);
    }
    info
}
