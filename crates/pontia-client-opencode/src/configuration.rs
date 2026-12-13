use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientDetection, ClientOperation, DetectionContext, ModelContext,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct OpenCodeConfiguration;

pub(crate) struct ManagedOpenCodeConfiguration(Arc<crate::shared::Shared>);

impl ManagedOpenCodeConfiguration {
    pub fn new(shared: Arc<crate::shared::Shared>) -> Self {
        Self(shared)
    }
}

macro_rules! configuration {
    ($type:ty, $shared:expr) => {
        impl ClientConfiguration for $type {
            fn supports_mode(&self, _: &str, mode: pontia_core::SessionMode) -> bool {
                matches!(
                    mode,
                    pontia_core::SessionMode::Default
                        | pontia_core::SessionMode::Restricted
                        | pontia_core::SessionMode::Yolo
                        | pontia_core::SessionMode::Bot
                )
            }

            fn supports_startup_model(&self) -> bool {
                true
            }

            fn supports_startup_reasoning_effort(&self) -> bool {
                true
            }

            fn supports_default_model(&self, key: &str) -> bool {
                key == "default"
            }

            fn set_default_model<'a>(
                &'a self,
                _: &'a str,
                model: &'a pontia_agent_control::sessions::SessionModel,
                _effort: Option<&'a str>,
                context: ModelContext<'a>,
            ) -> ClientOperation<'a, ()> {
                Box::pin(async move {
                    pontia_agent_control::client_contract::model_settings::write_json(
                        &crate::models::settings_path(context)?,
                        &model.id,
                    )?;
                    let shared: Arc<crate::shared::Shared> = $shared(self);
                    let manager = shared.settings_manager(&context.detection_context())?;
                    if let Some(service) = manager.discover().await? {
                        service.client.reload().await?;
                    }
                    Ok(())
                })
            }

            fn list_models<'a>(
                &'a self,
                _: &'a Value,
                context: ModelContext<'a>,
            ) -> ClientOperation<'a, pontia_agent_control::agent_clients::AgentClientModels> {
                Box::pin(async move {
                    let shared: Arc<crate::shared::Shared> = $shared(self);
                    crate::models::list(&shared, context).await
                })
            }

            fn probe_version<'a>(
                &'a self,
                _key: &'a str,
                context: &'a DetectionContext<'_>,
            ) -> ClientOperation<'a, Option<String>> {
                Box::pin(async move {
                    let Ok(Some(path)) = crate::setup::find_executable(context) else {
                        return Ok(None);
                    };
                    if !crate::setup::supports_v2(&path, context.vars).await {
                        return Ok(None);
                    }
                    Ok(context.cli_version(&path, "").await)
                })
            }

            fn detect(&self, _: &Value, context: &DetectionContext<'_>) -> ClientDetection {
                crate::setup::detect(context)
            }

            fn keys(&self) -> Vec<String> {
                vec!["default".into()]
            }

            fn presentation(&self, _: &str, _: &Value) -> (String, String) {
                ("OpenCode".into(), "opencode".into())
            }

            fn key(&self, _: &Value) -> Result<String> {
                Ok("default".into())
            }

            fn resolve(&self, key: &str) -> Result<Value> {
                if key != "default" {
                    return Err(Error::Domain(
                        "OpenCode requires the default client key".into(),
                    ));
                }
                Ok(json!({}))
            }
        }
    };
}

configuration!(OpenCodeConfiguration, |_| Arc::new(
    crate::shared::Shared::production(crate::service::ServiceHealth::default())
));
configuration!(
    ManagedOpenCodeConfiguration,
    |configuration: &ManagedOpenCodeConfiguration| configuration.0.clone()
);
