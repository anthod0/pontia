use agent_client_protocol::{Error, ErrorCode};
use pontia_core::domain::{FailureCategory, FailureInfo};

pub(crate) fn rpc_payload(error: &Error) -> serde_json::Value {
    let mut failure = FailureInfo::from_message(&error.message);
    failure.code = Some(error.code.value().to_string());
    if error.data.is_some() {
        failure.detail = Some(serde_json::json!(error).to_string());
    }
    if error.code == ErrorCode::AUTH_REQUIRED {
        failure.category = FailureCategory::Auth;
    } else if failure.category == FailureCategory::Unknown
        && matches!(error.code.value(), -32700 | -32603..=-32600)
    {
        failure.category = FailureCategory::Protocol;
    }
    failure.retryable = failure.category == FailureCategory::Network;
    serde_json::json!({"failure":failure, "error":error})
}

pub(crate) fn stopped(reason: &str) -> FailureInfo {
    let mut failure = FailureInfo::from_message(&format!("ACP prompt stopped: {reason}"));
    failure.code = Some(reason.to_owned());
    failure.category = match reason {
        "max_tokens" | "max_turn_requests" | "refusal" => FailureCategory::Model,
        _ => FailureCategory::Protocol,
    };
    failure.retryable = false;
    failure
}

pub(crate) fn disconnected(
    exit: Option<&pontia_runtime::ProcessExit>,
    exited: bool,
    message: Option<&str>,
) -> serde_json::Value {
    use std::os::unix::process::ExitStatusExt;

    let mut failure = FailureInfo::from_message(message.unwrap_or(if exited {
        "ACP agent process exited"
    } else {
        "ACP transport disconnected"
    }));
    failure.category = if exited {
        FailureCategory::ClientProcess
    } else {
        FailureCategory::Protocol
    };
    failure.retryable = false;
    let mut data = serde_json::json!({"reason": if exited { "acp_runtime_exited" } else { "acp_transport_disconnected" }});
    if let Some(exit) = exit {
        let tail = String::from_utf8_lossy(&exit.stderr_tail);
        data["exit_code"] = serde_json::json!(exit.status.code());
        data["signal"] = serde_json::json!(exit.status.signal());
        data["stderr_tail"] = serde_json::json!(tail);
        failure.code = exit
            .status
            .code()
            .map(|code| format!("exit_code:{code}"))
            .or_else(|| {
                exit.status
                    .signal()
                    .map(|signal| format!("signal:{signal}"))
            });
        failure.summary = format!("ACP agent process exited ({})", exit.status);
        if !tail.is_empty() {
            failure.detail = Some(tail.into_owned());
        }
    }
    data["failure"] = serde_json::json!(failure);
    data
}
