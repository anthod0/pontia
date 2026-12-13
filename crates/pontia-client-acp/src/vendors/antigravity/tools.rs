use crate::tool_use::{ToolKind, ToolSchema};

pub(super) fn schema() -> ToolSchema {
    ToolSchema {
        names: &[
            ("run_command", ToolKind::Shell),
            ("search_web", ToolKind::WebSearch),
            ("view_file", ToolKind::Read),
            ("replace_file_content", ToolKind::Edit),
            ("multi_replace_file_content", ToolKind::Edit),
            ("write_to_file", ToolKind::Write),
        ],
        aliases: &[
            ("command", "CommandLine"),
            ("query", "Query"),
            ("path", "Path"),
            ("path", "AbsolutePath"),
            ("path", "TargetFile"),
            ("start_line", "StartLine"),
            ("end_line", "EndLine"),
            ("edits", "ReplacementChunks"),
        ],
        replacement: Some(("TargetContent", "ReplacementContent")),
        ..Default::default()
    }
}
