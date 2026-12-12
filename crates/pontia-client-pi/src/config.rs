use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientOperation, DetectionContext, model_settings,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};

pub struct PiConfiguration;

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
        _: &'a std::path::Path,
    ) -> ClientOperation<'a, model_settings::NativeEfforts> {
        Box::pin(async move {
            let root = std::env::var_os("PI_CODING_AGENT_DIR")
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::home_dir().map(|home| home.join(".pi/agent")))
                .ok_or_else(|| Error::Domain("Cannot locate Pi settings".into()))?;
            let value =
                model_settings::read_string(&root.join("settings.json"), "defaultThinkingLevel")?;
            Ok(model_settings::native_efforts(
                models,
                |_| value.clone(),
                |_| true,
            ))
        })
    }

    fn set_default_model<'a>(
        &'a self,
        _: &'a str,
        model: &'a pontia_agent_control::sessions::SessionModel,
        effort: Option<&'a str>,
        home: &'a std::path::Path,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let (provider, id) = model
                .id
                .split_once('/')
                .ok_or_else(|| Error::Domain("Invalid Pi model".into()))?;
            // Load the SDK inside Pi so standalone installations work without a Node package.
            let extension = tempfile::Builder::new().suffix(".ts").tempfile()?;
            std::fs::write(extension.path(), include_str!("default-model.ts"))?;
            let mut command = tokio::process::Command::new("pi");
            command
                .current_dir(home)
                .args([
                    "--mode",
                    "rpc",
                    "--no-session",
                    "--no-extensions",
                    "--extension",
                ])
                .arg(extension.path())
                .env("PONTIA_PI_PROVIDER", provider)
                .env("PONTIA_PI_MODEL", id)
                .env("PONTIA_PI_EFFORT", effort.unwrap_or_default())
                .kill_on_drop(true);
            let output = tokio::time::timeout(std::time::Duration::from_secs(30), command.output())
                .await
                .map_err(|_| Error::Unavailable("Pi settings write timed out".into()))??;
            if !output.status.success()
                || !String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line == "pontia-model-saved")
            {
                return Err(Error::Unavailable("Could not save Pi default model".into()));
            }
            Ok(())
        })
    }

    fn list_models<'a>(
        &'a self,
        _effective: &'a Value,
        directory: &'a std::path::Path,
    ) -> pontia_agent_control::client_contract::ClientOperation<
        'a,
        pontia_agent_control::agent_clients::AgentClientModels,
    > {
        Box::pin(async move { crate::models::list(directory).await })
    }

    fn probe_version<'a>(
        &'a self,
        _key: &'a str,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, Option<String>> {
        Box::pin(async move {
            let Ok(Some(path)) = context.executable("pi") else {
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
        context.command("pi")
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
