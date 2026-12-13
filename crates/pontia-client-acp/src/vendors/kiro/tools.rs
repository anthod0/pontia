use crate::tool_use::{ToolKind, ToolSchema};

pub(super) fn schema() -> ToolSchema {
    ToolSchema {
        names: &[
            ("execute_bash", ToolKind::Shell),
            ("executebash", ToolKind::Shell),
            ("fs_read", ToolKind::Read),
            ("fs_write", ToolKind::Write),
        ],
        read: Some(|args| {
            let Some(operations) = args.get("operations") else {
                return Some(args);
            };
            let [operation] = operations.as_array()?.as_slice() else {
                return None;
            };
            (operation["mode"] == "Line").then_some(operation)
        }),
        write_is_edit: Some(|args| {
            matches!(args["command"].as_str(), Some("strReplace" | "insert"))
        }),
        replacement: Some(("oldStr", "newStr")),
        ..Default::default()
    }
}
