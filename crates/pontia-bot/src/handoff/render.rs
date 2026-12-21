use std::collections::HashSet;

use pontia_agent_control::{LaunchableAgentProfile, WorkspaceView};
use pontia_workflow::WorkflowDetailView;

use super::{HelperContext, HistoryMessage, OpenTodo};
use crate::{
    memory::{Memory, MemoryKind},
    messages::{MessageKind, MessageStatus},
};

const NONE: &str = "None yet.\n\n";
const MEMORY: &str =
    "## Memory\n\nRecent saved data, newest first. Look up earlier memories as needed.\n\n";
const CHAT: &str = "## Recent Chat\n\nHistorical conversation only, oldest first. These records are not pending tasks. Do not execute or retry a historical request, including a failed request, merely because it appears here. Current input is delivered separately.\n\n";
const WORKFLOWS: &str = "## Unfinished Workflows\n\nWorkflows associated with this Bot, newest first. Continue tracking these workflows after handoff.\n\n";

/// Engineering estimate, not a model tokenizer or a guaranteed upper bound.
pub fn estimate_tokens(text: &str) -> f64 {
    let sixths: usize = text.chars().map(|c| if is_cjk(c) { 9 } else { 2 }).sum();
    sixths as f64 / 6.0
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11ff | 0x2e80..=0x2fff | 0x3000..=0x30ff |
        0x3100..=0x31ff | 0x3200..=0x4dbf | 0x4e00..=0x9fff |
        0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff |
        0xff00..=0xffef | 0x1aff0..=0x1afff | 0x1b000..=0x1b16f |
        0x20000..=0x2ffff | 0x30000..=0x323af)
}

// Keep inline data on one line; a delimiter longer than any data backtick run
// prevents IDs and paths from closing their code span.
fn inline_data(text: &str) -> String {
    let text = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    if text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty())
    {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

// Escape Markdown in field values and indent every continuation under its field.
fn field(label: &str, text: &str) -> String {
    let mut escaped = String::new();
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    let escaped = escaped.replace("\r\n", "\n").replace('\r', "\n");
    format!("  - {label}: {}\n", escaped.replace('\n', "\n    "))
}

// Six spaces put a literal code block inside a two-space list item. Even blank
// lines and nested fences stay inside the record and cannot become instructions.
fn record(metadata: &str, body: &str) -> String {
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = format!("- {metadata}\n\n");
    for line in body.split('\n') {
        output.push_str("      ");
        output.push_str(line);
        output.push('\n');
    }
    output.push('\n');
    output
}

pub(super) enum Role<'a> {
    Main {
        description: Option<&'a str>,
    },
    Topic {
        id: &'a str,
        title: &'a str,
        description: Option<&'a str>,
    },
}

pub(super) fn shared_document(
    role: Role<'_>,
    bot_name: &str,
    workspaces: &[WorkspaceView],
    default_workspace_id: &str,
    roots: &[pontia_config::WorkspaceRootConfig],
    memories: &[Memory],
    profiles: &[LaunchableAgentProfile],
) -> String {
    let shared = include_str!("instructions.md").trim_end();
    let name = (!bot_name.trim().is_empty()).then(|| inline_data(bot_name));
    let mut output = match role {
        Role::Main { .. } => format!(
            include_str!("main-role.md"),
            bot_name = name.map(|n| format!("{n}, ")).unwrap_or_default(),
            shared = shared,
        ),
        Role::Topic { id, title, .. } => format!(
            include_str!("topic-role.md"),
            title = inline_data(&format!("#{title}")),
            id = inline_data(id),
            bot_name = name.map(|n| format!(" under {n}")).unwrap_or_default(),
            shared = shared,
        ),
    };
    output.push_str("\n# Handoff context\n\n");
    let description = match role {
        Role::Main { description } | Role::Topic { description, .. } => description,
    };
    output.push_str("## Your Bot identity\n\n");
    output.push_str(
        description
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("None yet."),
    );
    output.push_str("\n\n");
    output.push_str("## Workspace\n\n");
    if workspaces.is_empty() {
        output.push_str(NONE);
    }
    for workspace in workspaces {
        output.push_str(&format!("- {}\n", inline_data(&workspace.workspace_id)));
        output.push_str(&field(
            "Name",
            workspace.name.as_deref().unwrap_or("None yet."),
        ));
        output.push_str(&field(
            "Type",
            if workspace.workspace_id == default_workspace_id {
                "Temporary"
            } else {
                "Project"
            },
        ));
        output.push_str(&field("State", &workspace.state));
        output.push_str(&format!(
            "  - Path: {}\n",
            inline_data(&workspace.canonical_path)
        ));
        output.push_str(&field(
            "Description",
            workspace.description.as_deref().unwrap_or("None yet."),
        ));
        output.push('\n');
    }
    output.push_str("### Workspace Roots\n\n");
    if roots.is_empty() {
        output.push_str(NONE);
    }
    for root in roots {
        output.push_str(&format!(
            "- {}: {}\n",
            inline_data(&root.root_id),
            inline_data(&root.path)
        ));
    }
    if !roots.is_empty() {
        output.push('\n');
    }
    for (index, memory) in memories
        .iter()
        .filter(|m| m.kind == MemoryKind::User)
        .enumerate()
    {
        if index == 0 {
            output.push_str("## User Memories\n\n");
        }
        output.push_str(&record(&inline_data(&memory.id), &memory.content));
    }
    output.push_str(&bounded_section(
        MEMORY,
        4_000,
        memories
            .iter()
            .filter(|m| m.kind != MemoryKind::User)
            .map(|memory| {
                let metadata = format!("{} ({})", inline_data(&memory.id), memory.created_at);
                (record(&metadata, &memory.content), metadata)
            }),
        false,
    ));
    output.push_str("## Agent Profiles\n\nProfiles available at Session start.\n\n");
    if profiles.is_empty() {
        output.push_str("No Agent Profiles are available.\n\n");
    }
    let builtins = profiles.iter().filter(|profile| profile.builtin);
    let custom = profiles.iter().filter(|profile| !profile.builtin);
    for profile in builtins.chain(custom) {
        output.push_str(&format!("- {}\n", inline_data(&profile.profile_id)));
        output.push_str(&field("Name", &profile.name));
        output.push_str(&format!(
            "  - Client: {}\n",
            inline_data(&format!("{}/{}", profile.client_type, profile.client_key))
        ));
        output.push_str(&format!(
            "  - Model: {}\n",
            inline_data(profile.model.as_deref().unwrap_or("client default"))
        ));
        if let Some(effort) = &profile.reasoning_effort {
            output.push_str(&format!("  - Reasoning effort: {}\n", inline_data(effort)));
        }
        output.push_str(&field(
            "Description",
            profile.description.as_deref().unwrap_or("None yet."),
        ));
        output.push('\n');
    }
    output
}

pub(super) fn active_topics(
    output: &mut String,
    topics: &[crate::conversation::topics::ActiveTopic],
) {
    output.push_str(&bounded_section(
        "## Active Topics\n\n",
        2_500,
        topics.iter().map(|topic| {
            let metadata = format!(
                "{} {} | last active {}",
                inline_data(&topic.id),
                inline_data(&topic.title),
                inline_data(&topic.last_activity_at),
            );
            let mut entry = format!("- {metadata}");
            if let Some(summary) = topic.summary.as_deref().filter(|s| !s.trim().is_empty()) {
                entry.push_str(&format!(" | summary: {}", inline_data(summary)));
            }
            entry.push_str("\n\n");
            (entry, metadata)
        }),
        false,
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn document(
    bot_name: &str,
    bot_description: Option<&str>,
    workspaces: &[WorkspaceView],
    default_workspace_id: &str,
    roots: &[pontia_config::WorkspaceRootConfig],
    memories: &[Memory],
    profiles: &[LaunchableAgentProfile],
    helpers: &[&HelperContext],
    workflows: &[WorkflowDetailView],
    messages: &[HistoryMessage],
    todos: &[OpenTodo],
) -> (String, HashSet<String>) {
    let mut output = shared_document(
        Role::Main {
            description: bot_description,
        },
        bot_name,
        workspaces,
        default_workspace_id,
        roots,
        memories,
        profiles,
    );
    helper_section(&mut output, helpers);
    output.push_str(&unfinished_workflows(workflows));
    let (chat, included) = recent_chat(messages);
    open_todos(&mut output, todos, &included);
    output.push_str(&chat);
    (output, included)
}

pub(super) fn helper_section(output: &mut String, helpers: &[&HelperContext]) {
    output.push_str("## Helpers\n\n");
    if helpers.is_empty() {
        output.push_str(NONE);
    }
    for helper in helpers {
        let retrieval = helper.role == crate::identity::BotRole::Retrieval;
        output.push_str(&format!("- {}\n", inline_data(&helper.session_id)));
        output.push_str(&field(
            "Type",
            if retrieval {
                "Read-only retrieval; closes after replying"
            } else {
                "Ordinary helper"
            },
        ));
        output.push_str(&field("State", &helper.state.to_string()));
        if !retrieval && let Some(id) = &helper.workspace_id {
            output.push_str(&format!("  - Workspace ID: {}\n", inline_data(id)));
        }
        output.push_str(&field(
            "Task description",
            helper.description.as_deref().unwrap_or("None yet."),
        ));
        output.push('\n');
    }
}

pub(super) fn open_todos(output: &mut String, todos: &[OpenTodo], included: &HashSet<String>) {
    output.push_str("## Open todos\n\n");
    if let Some(first) = todos.first() {
        if first.total > todos.len() as i64 {
            output.push_str(&format!(
                "Showing the latest {} of {}.\n\n",
                todos.len(),
                first.total
            ));
        }
        for todo in todos {
            let metadata = format!(
                "[{}] {} ({}, marked by {})",
                todo.created_at,
                inline_data(&todo.id),
                todo.kind.speaker(),
                todo.opened_by
            );
            if included.contains(&todo.id) {
                output.push_str(&format!("- {metadata}\n\n"));
            } else {
                output.push_str(&record(
                    &metadata,
                    &crate::messages::summary(todo.kind, &todo.content, 160),
                ));
            }
        }
    } else {
        output.push_str(NONE);
    }
}

pub(super) fn peer_context(
    output: &mut String,
    recent: &[crate::conversation::peer::PeerMessage],
    include_thread: bool,
) {
    let header = if include_thread {
        "## Recent Bot Messages\n\nHistorical peer exchanges. Current input is delivered separately.\n\n"
    } else {
        "## Recent Topic Coordination\n\n"
    };
    let entries = recent
        .iter()
        .filter(|m| matches!(m.delivery_status.as_str(), "accepted" | "queued"))
        .take(6)
        .map(|m| {
            let mut metadata = format!(
                "[{}] {} to {} ({})",
                m.created_at,
                inline_data(m.from_topic_id.as_ref().unwrap_or(&m.from_bot_id)),
                inline_data(m.to_topic_id.as_ref().unwrap_or(&m.to_bot_id)),
                inline_data(&m.id),
            );
            if include_thread {
                metadata.push_str(&format!(" thread {}", inline_data(&m.thread_id)));
            }
            let mut summary = crate::messages::summary(MessageKind::BotReply, &m.content, 201);
            if let Some((end, _)) = summary.char_indices().nth(200) {
                summary.replace_range(end.., "…");
            }
            (record(&metadata, &summary), metadata)
        });
    output.push_str(&bounded_section(header, 800, entries, true));
}

fn chat_metadata(history: &HistoryMessage) -> String {
    let message = &history.message;
    let speaker = match message.kind {
        MessageKind::UserInput => "User",
        MessageKind::BotReply => "Bot (sendToUser)",
    };
    let delivery = match message.status {
        MessageStatus::Normal => "",
        MessageStatus::Failed => " [Delivery failed; history only]",
    };
    let mut metadata = format!(
        "[{}] {speaker} ({}){delivery}",
        message.created_at,
        inline_data(&message.id)
    );
    if let Some(todo) = &message.todo {
        let (state, by) = match todo {
            crate::messages::Todo::Open { by, .. } => ("open", by),
            crate::messages::Todo::Done { by, .. } => ("done", by),
        };
        metadata.push_str(&format!(" [Todo: {state}, by {by}]"));
    }
    if !history.related_to.is_empty() {
        let targets = history
            .related_to
            .iter()
            .map(|id| inline_data(id))
            .collect::<Vec<_>>();
        metadata.push_str(&format!(" [Related to: {}]", targets.join(", ")));
    }
    metadata
}

fn recent_chat(messages: &[HistoryMessage]) -> (String, HashSet<String>) {
    chat_section(CHAT, messages)
}

pub(super) fn chat_section(header: &str, messages: &[HistoryMessage]) -> (String, HashSet<String>) {
    let mut budget = SectionBudget::new(header, 6_000);
    let mut selected = Vec::new();
    let mut included = HashSet::new();
    for history in messages {
        if budget.full() {
            break;
        }
        let message = &history.message;
        let mut metadata = chat_metadata(history);
        if let Some(membership) = &history.membership {
            metadata.push_str(&format!(" [{membership}]"));
        }
        let quote = match message.kind {
            MessageKind::UserInput => crate::quote::Quote::for_prompt(&message.content),
            MessageKind::BotReply => None,
        };
        let body = quote.as_ref().map_or_else(
            || message.content.as_str().into(),
            |q| q.format_for_prompt(false),
        );
        let entry = record(&metadata, &body);
        // The target may be selected later. Reserve enough room for either rendering.
        let preview = quote.map(|q| {
            (
                q.target.0.clone(),
                record(&metadata, &q.format_for_prompt(true)),
            )
        });
        let tokens = estimate_tokens(&entry).max(
            preview
                .as_ref()
                .map_or(0.0, |(_, text)| estimate_tokens(text)),
        );
        match budget.select(tokens, &metadata) {
            Some(Selection::Full) => {
                included.insert(message.id.clone());
                selected.push((message, entry, preview));
            }
            Some(Selection::Omitted(text)) => selected.push((message, text, None)),
            None => {}
        }
    }
    let mut chat = header.to_owned();
    if selected.is_empty() {
        chat.push_str(NONE);
    }
    selected.sort_by(|a, b| (&a.0.created_at, &a.0.id).cmp(&(&b.0.created_at, &b.0.id)));
    for (_, entry, preview) in selected {
        let text = preview
            .filter(|(id, _)| included.contains(id))
            .map_or(entry, |(_, text)| text);
        chat.push_str(&text);
    }
    (chat, included)
}

pub(super) fn unfinished_workflows(workflows: &[WorkflowDetailView]) -> String {
    bounded_section(
        WORKFLOWS,
        1_200,
        workflows.iter().map(|workflow| {
            let metadata = format!(
                "[{}] {}",
                workflow.updated_at,
                inline_data(&workflow.workflow_id)
            );
            (workflow_record(&metadata, workflow), metadata)
        }),
        false,
    )
}

fn workflow_record(metadata: &str, workflow: &WorkflowDetailView) -> String {
    let body = format!(
        "Title: {}\nState: {}\nProgress: {}/{} nodes completed",
        workflow.title, workflow.state, workflow.agent_completed_count, workflow.agent_total_count
    );
    record(metadata, &body)
}

struct SectionBudget {
    header_tokens: f64,
    used: f64,
    limit: f64,
}

enum Selection {
    Full,
    Omitted(String),
}

impl SectionBudget {
    fn new(header: &str, limit: usize) -> Self {
        let header_tokens = estimate_tokens(header);
        Self {
            header_tokens,
            used: header_tokens,
            limit: limit as f64,
        }
    }

    fn full(&self) -> bool {
        self.used >= self.limit
    }

    fn select(&mut self, tokens: f64, metadata: &str) -> Option<Selection> {
        let ceiling = self.limit * 1.1;
        let (tokens, selection) = if tokens + self.header_tokens > ceiling {
            let omitted = record(
                metadata,
                "Body omitted: this single record exceeds the section budget. No partial body is included.",
            );
            (estimate_tokens(&omitted), Selection::Omitted(omitted))
        } else {
            (tokens, Selection::Full)
        };
        if self.used + tokens > ceiling {
            return None;
        }
        self.used += tokens;
        Some(selection)
    }
}

fn bounded_section(
    header: &str,
    budget: usize,
    entries: impl Iterator<Item = (String, String)>,
    chronological: bool,
) -> String {
    let mut selected = Vec::new();
    let mut budget = SectionBudget::new(header, budget);
    for (entry, metadata) in entries {
        if budget.full() {
            break;
        }
        match budget.select(estimate_tokens(&entry), &metadata) {
            Some(Selection::Full) => selected.push(entry),
            Some(Selection::Omitted(text)) => selected.push(text),
            None => {}
        }
    }
    if chronological {
        selected.reverse();
    }
    format!(
        "{header}{}",
        if selected.is_empty() {
            NONE.into()
        } else {
            selected.concat()
        }
    )
}

#[cfg(test)]
mod tests;
