use crate::runtime::{CodexRuntime, CodexServerTarget};
use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientOperation, DetectionContext, ModelContext, model_settings,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::path::Path;

pub struct CodexConfiguration;

impl ClientConfiguration for CodexConfiguration {
    fn trust_directory<'a>(&'a self, _: &'a str, directory: &'a Path) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let directory = directory.to_str().ok_or_else(|| {
                Error::Domain("Codex directory trust requires a UTF-8 path".into())
            })?;
            let key = directory.replace('\\', "\\\\").replace('"', "\\\"");
            let home = pontia_config::pontia_home(&std::env::vars().collect())?;
            let runtime = CodexRuntime::ensure(&home, CodexServerTarget::Background).await?;
            let response = write_config(
                &runtime,
                &format!("projects.\"{key}\".trust_level"),
                "trusted",
            )
            .await?;
            match response["status"].as_str() {
                Some("ok") => Ok(()),
                Some("okOverridden") => Err(Error::Domain(format!(
                    "Codex directory trust is overridden for {directory}"
                ))),
                _ => Err(Error::Domain(
                    "Codex did not confirm directory trust".into(),
                )),
            }
        })
    }

    fn supports_mode(&self, _key: &str, mode: pontia_core::SessionMode) -> bool {
        use pontia_core::SessionMode::*;
        matches!(mode, Default | Yolo | Memory | Bot)
    }

    fn supports_startup_model(&self) -> bool {
        true
    }

    fn supports_startup_reasoning_effort(&self) -> bool {
        true
    }

    fn native_efforts<'a>(
        &'a self,
        _: &'a str,
        models: &'a [pontia_agent_control::sessions::SessionModel],
        context: ModelContext<'a>,
    ) -> ClientOperation<'a, model_settings::NativeEfforts> {
        Box::pin(async move {
            let runtime = CodexRuntime::running(&context.detection_context()).await?;
            let value = match std::fs::read_to_string(runtime.codex_home().join("config.toml")) {
                Ok(text) => toml::from_str::<toml::Table>(&text)
                    .map_err(|_| Error::Domain("Invalid Codex configuration".into()))?
                    .get("model_reasoning_effort")
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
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
            let runtime = CodexRuntime::running(&context.detection_context()).await?;
            let edits = json!([
                {"keyPath":"model","value":model.id,"mergeStrategy":"replace"},
                {"keyPath":"model_reasoning_effort","value":effort,"mergeStrategy":"replace"}
            ]);
            let response = runtime
                .connection()
                .await?
                .call("config/batchWrite", json!({"edits": edits}))
                .await?;
            match response["status"].as_str() {
                Some("ok" | "okOverridden") => Ok(()),
                _ => Err(Error::Domain(
                    "Codex did not confirm the default model".into(),
                )),
            }
        })
    }

    fn list_models<'a>(
        &'a self,
        _: &'a Value,
        context: ModelContext<'a>,
    ) -> pontia_agent_control::client_contract::ClientOperation<
        'a,
        pontia_agent_control::agent_clients::AgentClientModels,
    > {
        Box::pin(crate::CodexService::available_models(context))
    }

    fn probe_version<'a>(
        &'a self,
        _key: &'a str,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, Option<String>> {
        Box::pin(async move {
            let Ok(path) =
                crate::setup::resolve_executable(context.search_path(), context.pontia_home)
            else {
                return Ok(None);
            };
            Ok(context.cli_version(&path, "codex-cli ").await)
        })
    }

    fn detect(
        &self,
        _: &Value,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        crate::setup::detect(context)
    }
    fn keys(&self) -> Vec<String> {
        vec!["default".into()]
    }
    fn presentation(&self, _key: &str, _effective: &Value) -> (String, String) {
        ("Codex".into(), "codex".into())
    }
    fn key(&self, _metadata: &Value) -> Result<String> {
        Ok("default".into())
    }
    fn resolve(&self, key: &str) -> Result<Value> {
        if key != "default" {
            return Err(Error::Domain(
                "Codex requires the default client key".into(),
            ));
        }
        Ok(json!({}))
    }
}

async fn write_config(runtime: &CodexRuntime, key: &str, value: &str) -> Result<Value> {
    let connection = runtime.connection().await?;
    // Codex preserves unrelated settings and comments on an individual write.
    // Concurrent config.toml writes by separate Codex processes can lose edits,
    // even with expectedVersion.
    let response = connection
        .call(
            "config/value/write",
            json!({
                "keyPath": key,
                "value": value,
                "mergeStrategy": "replace",
            }),
        )
        .await?;
    Ok(response)
}
