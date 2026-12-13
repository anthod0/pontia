use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientOperation, DetectionContext, ModelContext, model_settings,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};

pub struct PiConfiguration;

fn settings_path(context: ModelContext<'_>) -> Result<std::path::PathBuf> {
    let home = || {
        context
            .vars
            .get("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| Error::Domain("Cannot locate Pi settings".into()))
    };
    let dir = match context.vars.get("PI_CODING_AGENT_DIR").map(String::as_str) {
        None | Some("") => home()?.join(".pi/agent"),
        Some("~") => home()?,
        Some(path) if path.starts_with("~/") => home()?.join(&path[2..]),
        Some(path) => context.pontia_home.join(path),
    };
    Ok(dir.join("settings.json"))
}

impl ClientConfiguration for PiConfiguration {
    fn supports_mode(&self, _key: &str, mode: pontia_core::SessionMode) -> bool {
        use pontia_core::SessionMode::*;
        matches!(mode, Default | Yolo | Restricted | Bot)
    }

    fn private_directory_files(
        &self,
    ) -> &'static [pontia_agent_control::client_contract::LaunchFile] {
        &[pontia_agent_control::client_contract::LaunchFile {
            path: ".pi/settings.json",
            contents: r#"{"steeringMode":"all"}"#,
        }]
    }

    fn supports_startup_reasoning_effort(&self) -> bool {
        true
    }

    fn supports_startup_model(&self) -> bool {
        true
    }

    fn native_efforts<'a>(
        &'a self,
        _: &'a str,
        models: &'a [pontia_agent_control::sessions::SessionModel],
        context: ModelContext<'a>,
    ) -> ClientOperation<'a, model_settings::NativeEfforts> {
        Box::pin(async move {
            let value =
                model_settings::read_string(&settings_path(context)?, "defaultThinkingLevel")?;
            Ok(model_settings::native_efforts(
                models,
                |_| value.clone(),
                |_| true,
            ))
        })
    }

    fn supports_default_model(&self, key: &str) -> bool {
        key == "default"
    }

    fn set_default_model<'a>(
        &'a self,
        _: &'a str,
        model: &'a pontia_agent_control::sessions::SessionModel,
        effort: Option<&'a str>,
        context: ModelContext<'a>,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let (provider, id) = model
                .id
                .split_once('/')
                .ok_or_else(|| Error::Domain("Invalid Pi model".into()))?;
            model_settings::update_strings(
                &settings_path(context)?,
                [
                    ("defaultProvider", Some(provider)),
                    ("defaultModel", Some(id)),
                    ("defaultThinkingLevel", effort),
                ],
            )
        })
    }

    fn list_models<'a>(
        &'a self,
        _effective: &'a Value,
        context: ModelContext<'a>,
    ) -> pontia_agent_control::client_contract::ClientOperation<
        'a,
        pontia_agent_control::agent_clients::AgentClientModels,
    > {
        Box::pin(async move { crate::models::list(context).await })
    }

    fn probe_version<'a>(
        &'a self,
        _key: &'a str,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, Option<String>> {
        Box::pin(async move {
            let Ok(Some(path)) = crate::setup::executable(context) else {
                return Ok(None);
            };
            Ok(context.cli_version(&path, "").await)
        })
    }

    fn detect(
        &self,
        _effective: &Value,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        crate::setup::detect(context)
    }
    fn keys(&self) -> Vec<String> {
        vec!["default".into()]
    }
    fn presentation(&self, _key: &str, _effective: &Value) -> (String, String) {
        ("Pi".into(), "pi".into())
    }
    fn key(&self, _metadata: &Value) -> Result<String> {
        Ok("default".into())
    }

    fn resolve(&self, key: &str) -> Result<Value> {
        if key != "default" {
            return Err(Error::Domain("Pi requires the default client key".into()));
        }
        Ok(json!({}))
    }
}
