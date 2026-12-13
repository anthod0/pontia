use crate::tool_use::{ToolKind, ToolSchema};

pub(super) fn schema() -> ToolSchema {
    ToolSchema {
        names: &[
            ("run_terminal_cmd", ToolKind::Shell),
            ("search_replace", ToolKind::Edit),
        ],
        aliases: &[("path", "target_file")],
        title_command: Some(|update| {
            update["title"]
                .as_str()?
                .strip_prefix("Execute `")?
                .strip_suffix('`')
                .filter(|s| !s.trim().is_empty())
        }),
        ..Default::default()
    }
}
