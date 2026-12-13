use crate::install::Installer;
use pontia_agent_control::client_contract::install::updates;
use pontia_runtime::client_operations::ScriptSource;
use std::path::{Path, PathBuf};

pub(super) fn installer() -> Installer {
    Installer {
        key: "grok",
        binary: "grok",
        target: ".grok/bin/grok",
        version_prefix: super::VERSION_PREFIX,
        source: ScriptSource {
            url: "https://x.ai/cli/install.sh",
            allowed_hosts: &["x.ai"],
        },
        login: "grok login",
        headless: "grok login --device-auth",
        docs: "https://docs.x.ai/build/overview",
        latest: |context| Some(updates::npm_latest(context, "@xai-official/grok")),
        options: crate::install::InstallOptions {
            path_variables: &["GROK_HOME"],
            auth_var: Some("XAI_API_KEY"),
            npm: Some("@xai-official/grok"),
            publish: true,
            native: |real, home| real.starts_with(home.join(".grok/downloads")),
            credentials: |context| {
                context
                    .vars
                    .get("GROK_HOME")
                    .map(PathBuf::from)
                    .or_else(|| context.vars.get("HOME").map(|h| Path::new(h).join(".grok")))
                    .is_some_and(|h| {
                        h.join("auth.json")
                            .metadata()
                            .is_ok_and(|m| m.is_file() && m.len() > 0)
                    })
            },
            ..Default::default()
        },
    }
}
