mod bot_context;
pub use bot_context::{dreaming_command, helper_command, session_messages, workspace_command};
mod bot_memory;
pub use bot_memory::{edit_memory, list_memories, memory_command, memory_graph};
mod agent_clients;
pub mod bots;
pub use agent_clients::{
    cancel_agent_client_operation, check_updates, delete_agent_client, get_agent_client,
    get_agent_client_operation, get_agent_client_quota, install_agent_client,
    latest_agent_client_operation, list_agent_client_models, list_agent_clients,
    patch_agent_client, refresh_agent_client, set_agent_client_default_model, setup_agent_client,
    stream_agent_client_operation, upgrade_agent_client,
};
mod agent_profiles;
mod client_auth;
pub(crate) use client_auth::no_store;
pub use client_auth::{
    cancel_client_auth_session, get_client_auth, get_client_auth_session, logout_client_auth,
    probe_client_auth, start_client_auth_session, stream_client_auth_session,
    submit_client_auth_input,
};
mod system;
pub use system::{
    get_update, patch_system_settings, semantic_backfill, semantic_purge, semantic_status,
    start_update, system_settings, system_version,
};

mod auth;
pub(crate) mod authentication;
mod branch_replay;
mod dashboard_events;
mod events;
mod git;
mod git_status;
pub(crate) mod git_write;
mod idempotency;
mod interactions;
mod messages;
pub use interactions::{get_interaction, list_interactions, respond_interaction};
mod delivery_targets;
mod live_output;
mod response;
pub(crate) mod schedules;
mod session_guard;
mod sessions;
mod shutdown;
pub(crate) mod triggers;
pub(crate) use shutdown::shutdown_agents;
mod timeline;
mod turns;
pub(crate) mod workflows;
mod workspaces;

pub use agent_profiles::{
    create_agent_profile, delete_agent_profile, get_agent_profile, list_agent_profiles,
    profile_command, update_agent_profile,
};
pub use auth::validate_auth;
pub(crate) use authentication::authenticate;
pub use branch_replay::submit_branch_replay;
pub use dashboard_events::stream_dashboard_events;
pub use events::{stream_session_events, stream_turn_events};
pub use git::{
    get_workspace_git_branches, get_workspace_git_changes, get_workspace_git_commit,
    get_workspace_git_commit_diff, get_workspace_git_commits, get_workspace_git_diff,
};
pub use git_status::{get_workspace_git_status, refresh_workspace_git_status};
pub use live_output::stream_live_output;
pub use messages::{cancel_queued_message, list_queue, send_message};
pub use response::{ApiError, ApiResponse};
pub use sessions::{
    archive_session, compact_session, create_session, exit_session, fork_session, get_session,
    interrupt_session, pin_session, restart_session, resume_session, session_creation_options,
    session_overview, set_session_reasoning_effort, unarchive_session, unpin_session,
    update_session,
};
pub use timeline::{
    get_turn_timeline, get_turn_tree_history, get_turn_tree_updates, read_session_messages,
};
pub use turns::{get_turn, interrupt_turn, list_session_events, list_turn_events, list_turns};
pub(crate) use workflows::run_workflow;
pub use workflows::{
    WorkflowBlockRequest, WorkflowRunRequest, block_workflow_node, cancel_workflow,
    edit_workflow_definition, get_session_workflow, get_workflow_context, list_workflows,
    pause_workflow, resume_workflow,
};
pub use workspaces::{
    delete_workspace, get_workspace, list_workspace_root_entries, list_workspace_roots,
    list_workspaces, pick_workspace_files, register_workspace, rename_workspace,
};

pub(crate) mod mcp;
pub(crate) mod secrets;
mod uploads;
pub use uploads::{append_upload, complete_upload, create_upload, get_upload, upload_image};

mod session_files;
pub use session_files::{inspect_path, markdown_image, path_file_content, write_file_content};
