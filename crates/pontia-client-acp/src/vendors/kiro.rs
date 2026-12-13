pub(crate) mod auth;
mod bot;
pub(super) mod compaction;
mod install;
mod quota;
mod restricted;
mod settings;
mod steering;
mod tools;

use crate::CompactionProtocol;
use crate::relay::Observation;
use crate::vendor::Workspace;
use crate::{AcpAgentDefinition, AcpLaunch, RestrictedExecution, vendor::VendorHooks};
use pontia_core::client_capabilities::AgentClientCapabilities;
use pontia_core::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{path::Path, time::Duration};
pub(crate) use steering::SteeringReport;
use tokio::process::Command;

const VERSION_PREFIX: &str = "kiro-cli ";

pub(super) fn vendor() -> super::AcpVendor {
    super::AcpVendor {
        id: "kiro",
        definition,
        hooks: hooks(),
    }
}

fn definition() -> AcpAgentDefinition {
    AcpAgentDefinition {
        name: "Kiro".into(),
        launch: AcpLaunch {
            command: "kiro-cli".into(),
            args: vec!["acp".into(), "--agent-engine=v3".into()],
            env: BTreeMap::new(),
        },
        new_session_instructions_meta_key: None,
        capabilities: AgentClientCapabilities {
            context_usage: pontia_core::client_capabilities::ContextUsageCapability::Estimated,
            ..crate::ACP_MAX_CAPABILITIES
        },
        compaction: Some(CompactionProtocol::Kiro),
        interjection: None,
        restricted_execution: Some(&RestrictedExecution::Kiro),
    }
}

fn hooks() -> VendorHooks {
    VendorHooks {
        steering: Some(&steering::HOOKS),
        first_prompt: true,
        one_time_permissions: true,
        usage: Some(usage),
        model_windows: Some(|launch, cwd| Box::pin(model_windows(launch, cwd))),
        tools: tools::schema(),
        models: crate::vendor::ModelProbe {
            capability: "kiro",
            rotate: true,
            deferred: true,
            requires_delete: Some("Kiro model discovery requires sessionCapabilities.delete"),
            ..Default::default()
        },
        auth: Some(&auth::AUTH),
        version_prefix: Some(VERSION_PREFIX),
        installer: Some(install::installer),
        quota: Some(|mut command, args, timeout| {
            command.args(args);
            Box::pin(quota::query(command, timeout))
        }),
        write_settings: Some(|launch, model, effort, cwd| {
            Box::pin(settings::write(launch, model, effort, cwd))
        }),
        read_settings: Some(|launch, models, cwd| Box::pin(settings::read(launch, models, cwd))),
        ..Default::default()
    }
}

/// The ACP selector gives the model ID. The CLI catalog gives its window in tokens.
async fn model_windows(launch: &AcpLaunch, cwd: &Path) -> Result<BTreeMap<String, u64>> {
    #[derive(Deserialize)]
    struct Catalog {
        models: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        model_id: String,
        context_window_tokens: Option<u64>,
    }
    let mut command = Command::new(&launch.command);
    command
        .args(["chat", "--list-models", "--format", "json"])
        .envs(&launch.env)
        .current_dir(cwd)
        .kill_on_drop(true);
    pontia_runtime::clear_session_environment(command.as_std_mut());
    let output = tokio::time::timeout(Duration::from_secs(10), command.output())
        .await
        .map_err(|_| Error::Unavailable("Kiro model catalog timed out".into()))??;
    if !output.status.success() {
        return Err(Error::Unavailable(format!(
            "Kiro model catalog exited with {}",
            output.status
        )));
    }
    let catalog: Catalog = serde_json::from_slice(&output.stdout)?;
    Ok(catalog
        .models
        .into_iter()
        .filter_map(|model| {
            Some((
                model.model_id,
                model.context_window_tokens.filter(|size| *size > 0)?,
            ))
        })
        .collect())
}

fn info(update: &Value) -> Option<&Value> {
    (update["sessionUpdate"] == "session_info_update")
        .then(|| update.pointer("/_meta/kiro"))
        .flatten()
}

fn usage(context: &Value, update: &Value) -> Option<Observation> {
    let info = info(update)?;
    if info["replay"] == true {
        return None;
    }
    let percent = info["usagePercentage"].as_f64()?;
    if info["kind"] != "context_usage" || !(0.0..=100.0).contains(&percent) {
        return None;
    }
    let ratio = percent / 100.0;
    let size = context["current_model"]
        .as_str()
        .and_then(|model| context["model_windows"][model].as_u64());
    Some(Observation::UsageEstimate { ratio, size })
}

pub(super) const WORKSPACE: Workspace = Workspace {
    files: restricted::FILES,
    install_bot: Some(bot::install),
    meta: |mode| {
        use pontia_core::SessionMode;
        use serde_json::json;
        let value = match mode {
            SessionMode::Bot => json!({"modeId":"pontia-bot"}),
            SessionMode::Restricted => json!({"modeId":"pontia-restricted"}),
            SessionMode::Yolo => json!({"policyPreset":["allow-all"]}),
            SessionMode::Default => return Default::default(),
        };
        [("kiro".into(), value)].into_iter().collect()
    },
    ..Workspace::EMPTY
};
