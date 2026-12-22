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

fn enables_model(pattern: &str, qualified: &str, id: &str) -> bool {
    let exact = |text: &str| text.eq_ignore_ascii_case(qualified) || text.eq_ignore_ascii_case(id);
    if exact(pattern) {
        return true;
    }
    let pattern = match pattern.rsplit_once(':') {
        Some((base, "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max")) => base,
        _ => pattern,
    };
    if !pattern.contains(['*', '?', '[']) {
        return exact(pattern);
    }
    // Pi applies case-insensitive minimatch to both forms, with * limited to one segment.
    globset::GlobBuilder::new(pattern)
        .case_insensitive(true)
        .literal_separator(true)
        .build()
        .is_ok_and(|glob| {
            let matcher = glob.compile_matcher();
            matcher.is_match(qualified) || matcher.is_match(id)
        })
}

impl ClientConfiguration for PiConfiguration {
    fn supports_mode(&self, _key: &str, mode: pontia_core::SessionMode) -> bool {
        use pontia_core::SessionMode::*;
        matches!(mode, Default | Yolo | Memory | Bot)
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
            model_settings::update_strings_with(
                &settings_path(context)?,
                [
                    ("defaultProvider", Some(provider)),
                    ("defaultModel", Some(id)),
                    ("defaultThinkingLevel", effort),
                ],
                |settings| {
                    let Some(enabled) = settings.array_value("enabledModels") else {
                        return;
                    };
                    let patterns = enabled.elements();
                    if !patterns.is_empty()
                        && !patterns.iter().any(|item| {
                            item.as_string_lit()
                                .and_then(|s| s.decoded_value().ok())
                                .is_some_and(|pattern| enables_model(&pattern, &model.id, id))
                        })
                    {
                        enabled.append(model.id.as_str().into());
                    }
                },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saves_default_without_narrowing_or_duplicating_enabled_models() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let vars = std::collections::HashMap::from([("PI_CODING_AGENT_DIR".into(), ".".into())]);
        let context = ModelContext::global(root.path(), &vars);
        let model = serde_json::from_value(json!({
            "id":"deepseek/deepseek-flash","name":"Flash","description":"deepseek"
        }))
        .unwrap();
        for settings in [
            json!({}),
            json!({"enabledModels":[]}),
            json!({"enabledModels":["deepseek/deepseek-flash"]}),
            json!({"enabledModels":["DEEPSEEK-FLASH:high"]}),
            json!({"enabledModels":["other/model","DeepSeek/*"]}),
            json!({"enabledModels":["deepseek-fla?[h]:low"]}),
        ] {
            std::fs::write(&path, settings.to_string()).unwrap();
            PiConfiguration
                .set_default_model("default", &model, None, context)
                .await
                .unwrap();
            let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved.get("enabledModels"), settings.get("enabledModels"));
            assert_eq!(saved["defaultProvider"], "deepseek");
            assert_eq!(saved["defaultModel"], "deepseek-flash");
        }
    }

    #[test]
    fn wildcards_respect_model_path_segments() {
        let matches = |pattern| enables_model(pattern, "one/group/model", "group/model");
        assert!(matches("one/**"));
        assert!(matches("group/*"));
        assert!(!matches("one/*"));
        assert!(!matches("two/group/model"));
    }
}
