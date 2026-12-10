use std::path::Path;

use pontia_agent_control::{ClientControlStore, client_contract::install_launch_file};
use pontia_core::{Error, Result};

pub(crate) fn install(store: &ClientControlStore, directory: &Path) -> Result<()> {
    let root = directory.canonicalize()?;
    if root != directory {
        return Err(Error::Domain(
            "Kiro Bot launch directory no longer matches its binding".into(),
        ));
    }
    store.require_managed_launch_directory(&root)?;
    let agent = render(&root)?;
    super::restricted::SETTINGS.install(&root)?;
    install_launch_file(&root, ".kiro/agents/pontia-bot.json", agent.as_bytes())
}

fn render(root: &Path) -> Result<String> {
    // Kiro interprets a path rule as a glob. Never turn part of the bound root into a wildcard.
    let root = root
        .to_str()
        .filter(|path| !path.contains(['*', '?', '[', ']', '{', '}', '\\']))
        .ok_or_else(|| {
            Error::Domain(
                "Kiro Bot directory cannot be represented as a literal permission path".into(),
            )
        })?;
    let pattern = serde_json::to_string(&format!("{root}/**"))?;
    Ok(include_str!("bot.json").replace(r#""{{bot_tree}}""#, &pattern))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn rendered_agent_limits_both_write_tools_to_the_bound_tree() {
        let agent: Value =
            serde_json::from_str(&render(Path::new("/srv/bot/Al \"ice\"")).unwrap()).unwrap();
        let tree = "/srv/bot/Al \"ice\"/**";
        assert_eq!(agent["name"], "pontia-bot");
        assert_eq!(
            agent["tools"],
            json!(["read_file", "fs_write", "str_replace", "execute_bash"])
        );
        assert_eq!(agent["includeMcpJson"], false);
        assert_eq!(agent["includePowers"], false);
        assert_eq!(
            agent["permissions"],
            json!({"rules":[
                {"capability":"skill", "match":["**"], "effect":"deny"},
                {"capability":"fs_read", "match":["**"], "effect":"allow"},
                {"capability":"shell", "match":["**"], "effect":"allow"},
                {"capability":"fs_write", "match":["**"], "exclude":[tree], "effect":"deny"},
                {"capability":"fs_write", "match":[tree], "effect":"allow"}
            ]})
        );
    }

    #[test]
    fn glob_syntax_in_the_directory_cannot_widen_the_write_rule() {
        for root in [
            "/srv/*/alice",
            "/srv/bot?",
            "/srv/[ab]",
            "/srv/{a,b}",
            r"/srv/bot\alice",
        ] {
            assert!(render(Path::new(root)).is_err(), "{root}");
        }
    }
}
