use serde::Deserialize;
use serde_json::Value;
use std::fmt::Write;

pub(crate) fn local_credentials(
    config: &pontia_config::AppConfig,
) -> Result<(std::net::SocketAddr, String), String> {
    let addr = pontia::lifecycle::local_health_addr(config.bind_addr);
    match std::env::var(pontia_runtime::SESSION_TOKEN_ENV) {
        Ok(token) => {
            let addr = match std::env::var(pontia_bot::identity::TOOL_ADDR_ENV) {
                Ok(addr) => addr.parse().map_err(|_| "Invalid PONTIA_BOT_API_ADDR")?,
                Err(std::env::VarError::NotPresent) => addr,
                Err(_) => return Err("Invalid PONTIA_BOT_API_ADDR".into()),
            };
            Ok((addr, token))
        }
        Err(std::env::VarError::NotPresent) => Ok((
            addr,
            config
                .external_api_token
                .clone()
                .ok_or("Local API token is not configured")?,
        )),
        Err(_) => Err("Invalid PONTIA_SESSION_TOKEN".into()),
    }
}

#[derive(Deserialize)]
struct ApiResponse {
    data: Option<Value>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
    message: String,
}

pub(crate) async fn send(request: reqwest::RequestBuilder) -> Result<Value, String> {
    send_optional(request)
        .await?
        .ok_or_else(|| "Service response has no data".into())
}

pub(crate) async fn send_optional(
    request: reqwest::RequestBuilder,
) -> Result<Option<Value>, String> {
    let response = request
        .send()
        .await
        .map_err(|err| format!("Cannot reach pontiad: {err}"))?;
    let status = response.status();
    let body: ApiResponse = response
        .json()
        .await
        .map_err(|err| format!("Invalid service response: {err}"))?;
    if !status.is_success() {
        let error = body.error.ok_or("Service response has no error details")?;
        return Err(format!("{status}: {}: {}", error.code, error.message));
    }
    Ok(body.data)
}

pub(crate) fn print_data(data: &Value, json: bool) -> Result<(), String> {
    print_with_labels(data, json, |key| key)
}

pub(crate) fn print_with_labels(
    data: &Value,
    json: bool,
    label: fn(&str) -> &str,
) -> Result<(), String> {
    if json {
        println!(
            "{}",
            serde_json::to_string(data).map_err(|err| err.to_string())?
        );
    } else {
        print!("{}", plain_text(data, label));
    }
    Ok(())
}

/// Keep all returned fields available in text mode, including sources and opaque IDs.
fn plain_text(data: &Value, label: fn(&str) -> &str) -> String {
    let mut output = String::new();
    fields(data, 0, &mut output, label);
    output
}

fn fields(value: &Value, indent: usize, output: &mut String, label: fn(&str) -> &str) {
    match value {
        Value::Object(object) if !object.is_empty() => {
            for (key, value) in object {
                let title = label(key).replace('_', " ");
                write!(output, "{:indent$}{title}:", "").unwrap();
                field_value(value, indent, output, label);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for item in items {
                write!(output, "{:indent$}-", "").unwrap();
                field_value(item, indent, output, label);
            }
        }
        _ => {
            write!(output, "{:indent$}", "").unwrap();
            scalar(value, output);
            output.push('\n');
        }
    }
}

fn field_value(value: &Value, indent: usize, output: &mut String, label: fn(&str) -> &str) {
    if value.as_object().is_some_and(|v| !v.is_empty())
        || value.as_array().is_some_and(|v| !v.is_empty())
        || value.as_str().is_some_and(|v| v.contains('\n'))
    {
        output.push('\n');
        if let Some(text) = value.as_str() {
            for line in text.split('\n') {
                writeln!(output, "{:width$}{line}", "", width = indent + 2).unwrap();
            }
        } else {
            fields(value, indent + 2, output, label);
        }
    } else {
        output.push(' ');
        scalar(value, output);
        output.push('\n');
    }
}

fn scalar(value: &Value, output: &mut String) {
    match value {
        Value::String(text) => output.push_str(text),
        Value::Null => output.push_str("none"),
        Value::Array(_) | Value::Object(_) => output.push_str("(empty)"),
        Value::Bool(value) => output.push_str(if *value { "yes" } else { "no" }),
        Value::Number(value) => write!(output, "{value}").unwrap(),
    }
}
