use crate::shared::Shared;
use pontia_agent_control::client_contract::{
    ClientAuth, ClientOperation,
    auth::{
        AuthAccountInfo, AuthContext, AuthErrorCode, AuthEventSink, AuthFieldDescriptor,
        AuthFieldKind, AuthFieldOption, AuthFlowHandle, AuthFlowUpdate, AuthInput,
        AuthMethodDescriptor, AuthMethodKind, AuthSessionState, AuthState, AuthStep,
        CallbackRelayMode, ClientAuthStatus, StartLoginParams,
    },
};
use pontia_core::{Error, Result};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, path::Path, sync::Arc};
use tokio::sync::mpsc;

const KEY_SUFFIX: &str = ":key";
const OAUTH_SEPARATOR: &str = ":oauth:";

pub(crate) struct OpenCodeAuth {
    shared: Arc<Shared>,
}

impl OpenCodeAuth {
    pub(crate) fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }

    async fn snapshot(client: &crate::api::Client, directory: &str) -> Result<AuthSnapshot> {
        let integrations = client.integrations(directory).await?;
        let providers = client
            .providers(directory)
            .await?
            .into_iter()
            .filter_map(|provider| provider["id"].as_str().map(str::to_owned))
            .collect::<HashSet<_>>();
        Ok(AuthSnapshot::new(
            integrations
                .into_iter()
                .filter(|integration| {
                    integration["id"]
                        .as_str()
                        .is_some_and(|id| providers.contains(id))
                })
                .collect(),
        ))
    }
}

impl ClientAuth for OpenCodeAuth {
    fn supports_auth(&self, key: &str) -> bool {
        key == "default"
    }

    fn status<'a>(
        &'a self,
        _key: &'a str,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ClientAuthStatus> {
        Box::pin(async move {
            let result = async {
                let directory = directory(&context.pontia_home)?;
                let service = self
                    .shared
                    .settings_manager(&context.detection_context())?
                    .running()
                    .await?;
                Self::snapshot(&service.client, directory).await
            }
            .await;
            Ok(match result {
                Ok(snapshot) => snapshot.status(),
                Err(error) => ClientAuthStatus::new(AuthState::Unknown, Vec::new(), false)
                    .with_detail(error.to_string()),
            })
        })
    }

    fn start_login<'a>(
        &'a self,
        _key: &'a str,
        method_id: &'a str,
        params: StartLoginParams,
        context: &'a AuthContext,
        sink: AuthEventSink,
    ) -> ClientOperation<'a, AuthFlowHandle> {
        Box::pin(async move {
            let directory = directory(&context.pontia_home)?.to_owned();
            let client = self
                .shared
                .settings_manager(&context.detection_context())?
                .ensure()
                .await?
                .client;
            let snapshot = Self::snapshot(&client, &directory).await?;
            let method = snapshot
                .methods
                .iter()
                .find(|method| method.descriptor.id == method_id)
                .ok_or_else(|| {
                    Error::Domain(format!("Unknown OpenCode login method: {method_id}"))
                })?;
            let answer = form_answer(&method.form, &params)?;
            match &method.kind {
                LoginKind::Key => {
                    let key = required_param(&params, "api_key")?;
                    client
                        .connect_key(
                            &method.integration,
                            &directory,
                            json!({"key":key,"answer":answer}),
                        )
                        .await
                        .map_err(|_| Error::Domain("OpenCode rejected the API key login".into()))?;
                    sink.emit(AuthFlowUpdate::Completed).await;
                    Ok(AuthFlowHandle {
                        input: None,
                        cancel: Box::new(|| Box::pin(async { Ok(()) })),
                    })
                }
                LoginKind::OAuth { native_method } => {
                    let attempt = client
                        .start_oauth(
                            &method.integration,
                            &directory,
                            json!({"methodID":native_method,"answer":answer}),
                        )
                        .await
                        .map_err(|_| Error::Unavailable("OpenCode could not start OAuth".into()))?;
                    let attempt_id = required_string(&attempt, "attemptID")?;
                    if attempt["mode"] != "code" {
                        client
                            .cancel_oauth(&method.integration, &attempt_id, &directory)
                            .await?;
                        return Err(Error::Unsupported(
                            "This OpenCode OAuth method completes on the device".into(),
                        ));
                    }
                    let url = required_string(&attempt, "url")?;
                    let lifetime = attempt_lifetime(&attempt);
                    let (input, mut receiver) = mpsc::channel(1);
                    sink.emit(AuthFlowUpdate::Step {
                        state: AuthSessionState::AwaitingUser,
                        step: AuthStep::BrowserRedirect {
                            auth_url: url,
                            relay_mode: CallbackRelayMode::PasteAuthCode,
                            callback_hint: None,
                            message: attempt["instructions"].as_str().map(str::to_owned),
                        },
                        expires_in_secs: lifetime,
                    })
                    .await;
                    let watched_client = client.clone();
                    let watched_integration = method.integration.clone();
                    let watched_attempt = attempt_id.clone();
                    let watched_directory = directory.clone();
                    let watcher = tokio::spawn(async move {
                        let update = match receiver.recv().await {
                            Some(AuthInput::AuthCode { code }) if !code.trim().is_empty() => {
                                match watched_client
                                    .complete_oauth(
                                        &watched_integration,
                                        &watched_attempt,
                                        &watched_directory,
                                        code.trim(),
                                    )
                                    .await
                                {
                                    Ok(()) => AuthFlowUpdate::Completed,
                                    Err(_) => AuthFlowUpdate::Failed {
                                        code: AuthErrorCode::ProviderRejected,
                                        message: "OpenCode rejected the authorization code".into(),
                                        retryable: true,
                                    },
                                }
                            }
                            Some(_) => AuthFlowUpdate::Failed {
                                code: AuthErrorCode::InvalidInput,
                                message: "OpenCode OAuth requires an authorization code".into(),
                                retryable: true,
                            },
                            None => return,
                        };
                        sink.emit(update).await;
                    });
                    let cancel_client = client;
                    let cancel_integration = method.integration.clone();
                    Ok(AuthFlowHandle {
                        input: Some(input),
                        cancel: Box::new(move || {
                            Box::pin(async move {
                                watcher.abort();
                                cancel_client
                                    .cancel_oauth(&cancel_integration, &attempt_id, &directory)
                                    .await
                            })
                        }),
                    })
                }
            }
        })
    }

    fn logout<'a>(
        &'a self,
        _key: &'a str,
        scope: Option<&'a str>,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let client = self
                .shared
                .settings_manager(&context.detection_context())?
                .ensure()
                .await?
                .client;
            let snapshot = Self::snapshot(&client, directory(&context.pontia_home)?).await?;
            let credentials = snapshot
                .integrations
                .iter()
                .filter(|integration| {
                    scope.is_none_or(|scope| integration["id"].as_str() == Some(scope))
                })
                .flat_map(|integration| integration["connections"].as_array().into_iter().flatten())
                .filter(|connection| connection["type"] == "credential")
                .filter_map(|connection| connection["id"].as_str())
                .collect::<Vec<_>>();
            if credentials.is_empty() {
                return Err(Error::Domain(
                    "OpenCode has no stored credential to remove".into(),
                ));
            }
            for credential in credentials {
                client.remove_credential(credential).await?;
            }
            Ok(())
        })
    }
}

struct AuthSnapshot {
    integrations: Vec<Value>,
    methods: Vec<LoginMethod>,
}

impl AuthSnapshot {
    fn new(integrations: Vec<Value>) -> Self {
        let methods = integrations.iter().flat_map(login_methods).collect();
        Self {
            integrations,
            methods,
        }
    }

    fn status(&self) -> ClientAuthStatus {
        let methods = self
            .methods
            .iter()
            .map(|method| method.descriptor.clone())
            .collect();
        let connected = self
            .integrations
            .iter()
            .filter(|integration| {
                integration["connections"]
                    .as_array()
                    .is_some_and(|connections| !connections.is_empty())
            })
            .collect::<Vec<_>>();
        let healthy = connected.iter().any(|integration| {
            integration["connections"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|connection| connection.get("status").is_none())
        });
        let state = if connected.is_empty() {
            AuthState::Unauthenticated
        } else if healthy {
            AuthState::Authenticated
        } else {
            AuthState::Expired
        };
        let supports_logout = connected.iter().any(|integration| {
            integration["connections"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|connection| connection["type"] == "credential")
        });
        let mut status = ClientAuthStatus::new(state, methods, supports_logout);
        if !connected.is_empty() {
            let labels = connected
                .iter()
                .filter_map(|integration| integration["name"].as_str())
                .collect::<Vec<_>>();
            let providers = connected
                .iter()
                .filter_map(|integration| integration["id"].as_str())
                .collect::<Vec<_>>();
            status.account = Some(AuthAccountInfo {
                label: Some(labels.join(", ")),
                provider: Some(providers.join(",")),
                ..AuthAccountInfo::default()
            });
        }
        status
    }
}

struct LoginMethod {
    integration: String,
    kind: LoginKind,
    form: Vec<Value>,
    descriptor: AuthMethodDescriptor,
}

enum LoginKind {
    Key,
    OAuth { native_method: String },
}

fn login_methods(integration: &Value) -> Vec<LoginMethod> {
    let Some(integration_id) = integration["id"].as_str() else {
        return Vec::new();
    };
    let name = integration["name"].as_str().unwrap_or(integration_id);
    integration["methods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|method| {
            let form = method["form"].as_array().cloned().unwrap_or_default();
            let (id, kind, method_kind, remote_compatible) = match method["type"].as_str()? {
                "key" => (
                    format!("{integration_id}{KEY_SUFFIX}"),
                    LoginKind::Key,
                    AuthMethodKind::ApiKey,
                    true,
                ),
                "oauth" => {
                    let native = method["id"].as_str()?.to_owned();
                    (
                        format!("{integration_id}{OAUTH_SEPARATOR}{native}"),
                        LoginKind::OAuth {
                            native_method: native,
                        },
                        AuthMethodKind::OAuthCodePaste,
                        true,
                    )
                }
                _ => return None,
            };
            let mut fields = form_fields(&form);
            if matches!(kind, LoginKind::Key) {
                fields.insert(
                    0,
                    AuthFieldDescriptor {
                        name: "api_key".into(),
                        label: method["label"].as_str().unwrap_or("API key").to_owned(),
                        kind: AuthFieldKind::Secret,
                        required: true,
                        placeholder: None,
                        default_value: None,
                        description: None,
                    },
                );
            }
            Some(LoginMethod {
                integration: integration_id.into(),
                kind,
                form,
                descriptor: AuthMethodDescriptor {
                    id,
                    label: format!(
                        "{} ({name})",
                        method["label"].as_str().unwrap_or(
                            if matches!(method_kind, AuthMethodKind::ApiKey) {
                                "API key"
                            } else {
                                "OAuth"
                            }
                        )
                    ),
                    description: None,
                    kind: method_kind,
                    recommended: false,
                    remote_compatible,
                    start_fields: fields,
                },
            })
        })
        .collect()
}

fn form_fields(fields: &[Value]) -> Vec<AuthFieldDescriptor> {
    fields
        .iter()
        .filter(|field| field["hidden"] != true && field["type"] != "external")
        .filter_map(|field| {
            let name = field["key"].as_str()?.to_owned();
            let kind = match field["type"].as_str()? {
                "string" if field["options"].is_array() => AuthFieldKind::Select {
                    options: field["options"]
                        .as_array()?
                        .iter()
                        .filter_map(|option| {
                            Some(AuthFieldOption {
                                value: option["value"].as_str()?.into(),
                                label: option["label"].as_str()?.into(),
                            })
                        })
                        .collect(),
                },
                "string" if field["format"] == "uri" => AuthFieldKind::Url,
                "boolean" => AuthFieldKind::Select {
                    options: vec![
                        AuthFieldOption {
                            value: "true".into(),
                            label: "Yes".into(),
                        },
                        AuthFieldOption {
                            value: "false".into(),
                            label: "No".into(),
                        },
                    ],
                },
                "string" | "number" | "integer" | "multiselect" => AuthFieldKind::Text,
                _ => return None,
            };
            Some(AuthFieldDescriptor {
                name,
                label: field["title"]
                    .as_str()
                    .or_else(|| field["key"].as_str())?
                    .into(),
                kind,
                required: field["required"] == true
                    && field["when"].as_array().is_none_or(Vec::is_empty),
                placeholder: field["placeholder"].as_str().map(str::to_owned),
                default_value: field.get("default").and_then(default_string),
                description: field["description"].as_str().map(str::to_owned),
            })
        })
        .collect()
}

fn form_answer(fields: &[Value], params: &StartLoginParams) -> Result<Value> {
    let known = fields
        .iter()
        .filter_map(|field| field["key"].as_str())
        .chain(["api_key"])
        .collect::<HashSet<_>>();
    if let Some(unknown) = params
        .fields
        .keys()
        .find(|key| !known.contains(key.as_str()))
    {
        return Err(Error::Domain(format!(
            "Unknown OpenCode login field: {unknown}"
        )));
    }
    let mut answer = Map::new();
    for field in fields {
        let Some(key) = field["key"].as_str() else {
            continue;
        };
        let active = field_is_active(field, &answer);
        let raw = params
            .fields
            .get(key)
            .map(|value| value.trim())
            .unwrap_or("");
        if raw.is_empty() {
            if active && let Some(default) = field.get("default") {
                answer.insert(key.into(), default.clone());
            } else if field["required"] == true && active {
                return Err(Error::Domain(format!(
                    "OpenCode login field {key} is required"
                )));
            }
            continue;
        }
        if !active {
            return Err(Error::Domain(format!(
                "OpenCode login field {key} is not active"
            )));
        }
        let value = match field["type"].as_str() {
            Some("number") => json!(raw.parse::<f64>().map_err(|_| Error::Domain(format!(
                "OpenCode login field {key} must be a number"
            )))?),
            Some("integer") => json!(raw.parse::<i64>().map_err(|_| Error::Domain(format!(
                "OpenCode login field {key} must be an integer"
            )))?),
            Some("boolean") => json!(raw.parse::<bool>().map_err(|_| Error::Domain(format!(
                "OpenCode login field {key} must be true or false"
            )))?),
            Some("multiselect") => json!(
                raw.split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .collect::<Vec<_>>()
            ),
            _ => json!(raw),
        };
        answer.insert(key.into(), value);
    }
    Ok(Value::Object(answer))
}

fn field_is_active(field: &Value, answer: &Map<String, Value>) -> bool {
    field["when"].as_array().is_none_or(|conditions| {
        conditions
            .iter()
            .all(|condition| condition_matches(condition, answer))
    })
}

fn condition_matches(condition: &Value, answer: &Map<String, Value>) -> bool {
    let Some(key) = condition["key"].as_str() else {
        return false;
    };
    let Some(actual) = answer.get(key) else {
        return false;
    };
    let expected = &condition["value"];
    let hit = actual
        .as_array()
        .map_or(actual == expected, |values| values.contains(expected));
    match condition["op"].as_str() {
        Some("eq") => hit,
        Some("ne") => !hit,
        _ => false,
    }
}

fn required_param<'a>(params: &'a StartLoginParams, name: &str) -> Result<&'a str> {
    params
        .fields
        .get(name)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| Error::Domain(format!("OpenCode login field {name} is required")))
}

fn required_string(value: &Value, field: &str) -> Result<String> {
    value[field]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::Unavailable(format!("OpenCode OAuth response has no {field}")))
}

fn attempt_lifetime(attempt: &Value) -> Option<u64> {
    let created = attempt["time"]["created"].as_f64()?;
    let expires = attempt["time"]["expires"].as_f64()?;
    let seconds = (expires - created) / 1000.0;
    (seconds.is_finite() && seconds > 0.0).then_some(seconds as u64)
}

fn default_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        Value::Array(values) => Some(
            values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        ),
        _ => None,
    }
}

fn directory(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::Domain("Pontia home is not UTF-8".into()))
}
