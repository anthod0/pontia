use pontia_agent_control::client_contract::LaunchFile;

pub(super) const SETTINGS: LaunchFile = LaunchFile {
    path: ".kiro/settings/cli.json",
    contents: include_str!("cli.json"),
};

pub(crate) const FILES: &[LaunchFile] = &[
    SETTINGS,
    LaunchFile {
        path: ".kiro/agents/pontia-restricted.json",
        contents: include_str!("restricted.json"),
    },
];
