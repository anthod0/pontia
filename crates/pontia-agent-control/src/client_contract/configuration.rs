use pontia_core::Result;
use serde_json::Value;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Copy)]
pub struct ModelContext<'a> {
    pub pontia_home: &'a Path,
    pub workspace_dir: Option<&'a Path>,
    pub vars: &'a HashMap<String, String>,
}

impl<'a> ModelContext<'a> {
    pub fn global(pontia_home: &'a Path, vars: &'a HashMap<String, String>) -> Self {
        Self {
            pontia_home,
            vars,
            workspace_dir: None,
        }
    }

    pub fn cwd(self) -> &'a Path {
        self.workspace_dir.unwrap_or(self.pontia_home)
    }

    pub fn detection_context(self) -> super::DetectionContext<'a> {
        super::DetectionContext {
            pontia_home: self.pontia_home,
            vars: self.vars,
        }
    }
}

/// Client-owned interpretation of management identities and effective configuration.
pub trait ClientConfiguration: Send + Sync {
    /// Apply any directory trust needed by this client beyond its normal launch behavior.
    fn trust_directory<'a>(
        &'a self,
        _key: &'a str,
        _directory: &'a std::path::Path,
    ) -> super::ClientOperation<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    fn supports_mode(&self, _key: &str, mode: pontia_core::SessionMode) -> bool {
        mode == pontia_core::SessionMode::Default
    }

    /// Client files applied when preparing a persistent private launch directory.
    fn private_directory_files(&self) -> &'static [super::LaunchFile] {
        &[]
    }

    fn supports_startup_reasoning_effort(&self) -> bool {
        false
    }

    fn supports_startup_model(&self) -> bool {
        false
    }

    fn native_efforts<'a>(
        &'a self,
        _key: &'a str,
        _models: &'a [crate::sessions::SessionModel],
        _: ModelContext<'a>,
    ) -> super::ClientOperation<'a, super::model_settings::NativeEfforts> {
        Box::pin(async { Ok(Default::default()) })
    }

    fn supports_default_model(&self, _key: &str) -> bool {
        false
    }

    fn set_default_model<'a>(
        &'a self,
        _: &'a str,
        _model: &'a crate::sessions::SessionModel,
        _effort: Option<&'a str>,
        _: ModelContext<'a>,
    ) -> super::ClientOperation<'a, ()> {
        Box::pin(async move {
            Err(pontia_core::Error::Domain(
                "Client does not support default model changes".into(),
            ))
        })
    }

    fn list_models<'a>(
        &'a self,
        _effective: &'a Value,
        _: ModelContext<'a>,
    ) -> super::ClientOperation<'a, crate::agent_clients::AgentClientModels> {
        Box::pin(async {
            Err(pontia_core::Error::Unsupported(
                "This client does not support model listing before Session creation".into(),
            ))
        })
    }

    fn probe_version<'a>(
        &'a self,
        _key: &'a str,
        _context: &'a super::DetectionContext<'_>,
    ) -> super::ClientOperation<'a, Option<String>> {
        Box::pin(async { Ok(None) })
    }

    fn detect(
        &self,
        _effective: &Value,
        _context: &super::DetectionContext<'_>,
    ) -> super::ClientDetection {
        super::ClientDetection::unknown("No installation detector is available")
    }
    /// Identities supplied by the client integration.
    fn keys(&self) -> Vec<String>;
    /// Display name and stable CLI selector, owned by the integration.
    fn presentation(&self, key: &str, effective: &Value) -> (String, String);
    /// Read the key recorded on a Session without validating the current configuration.
    fn session_client_key<'a>(&self, _metadata: &'a Value) -> Option<&'a str> {
        None
    }
    fn key(&self, metadata: &Value) -> Result<String>;
    fn resolve(&self, key: &str) -> Result<Value>;
}
