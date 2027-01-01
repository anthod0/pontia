use clap::{Args, Subcommand};
use serde::Serialize;
use std::io::{IsTerminal, Read};

#[derive(Debug, Args)]
pub(crate) struct BotCommand {
    /// Print the result as JSON instead of plain text
    #[arg(long, global = true)]
    pub(super) json: bool,
    #[command(subcommand)]
    pub(super) command: BotTool,
}

#[derive(Debug, Subcommand)]
pub(super) enum BotTool {
    /// Create a Bot on this device (main Bot only)
    Create(CreateBot),
    /// Communicate with other Bots on this device
    #[command(subcommand)]
    Peer(PeerCommand),
    /// Discover and message topics or manage this Bot's topics
    #[command(subcommand)]
    Topic(TopicCommand),
    /// Ask a Bot to clarify ambiguous memories (dreaming)
    #[command(subcommand)]
    Dreaming(DreamingCommand),
    /// Create, message, inspect, transfer, compact, or close helpers; helpers use reply to report to their Bot
    #[command(subcommand)]
    Helper(HelperCommand),
    /// Read chat history across Bots on this device
    ChatHistory(ChatHistory),
    /// Read Session messages without changing execution state
    SessionMessages(SessionMessages),
    /// Update this Bot's configuration (main Bot only)
    Update(UpdateBot),
    /// Group user messages with an existing message
    #[command(subcommand)]
    Thread(ThreadCommand),
    /// Update a todo on an existing chat message
    #[command(subcommand)]
    Todo(TodoCommand),
    /// Send one complete reply to the user
    SendToUser(SendToUser),
    /// Register an existing directory or change a Workspace description
    #[command(subcommand)]
    Workspace(WorkspaceCommand),
    /// Read or maintain device memories
    Memory(MemoryArgs),
}

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(super) struct ChatHistory {
    /// Restrict history to one Bot
    #[arg(long, global = true)]
    bot_id: Option<String>,
    /// Read this topic instead of the main chat
    #[arg(long, conflicts_with = "message_id")]
    topic_id: Option<String>,
    /// Read a single message by ID
    #[arg(long, conflicts_with_all = ["before", "limit"])]
    message_id: Option<String>,
    /// Continue from next_before in the preceding page
    #[arg(long)]
    before: Option<String>,
    /// Maximum messages, from 1 to 100 (default: 10)
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=100))]
    limit: Option<u32>,
    #[command(subcommand)]
    command: Option<ChatHistoryCommand>,
}

#[derive(Debug, Args, Serialize)]
pub(super) struct CreateBot {
    #[arg(long)]
    name: String,
    #[arg(long, allow_hyphen_values = true)]
    description: Option<String>,
    #[arg(long)]
    client_type: String,
    #[arg(long, default_value = "default")]
    client_key: String,
    #[arg(long)]
    model: String,
    /// Prefer 'low' to keep the main Bot responsive
    #[arg(long)]
    reasoning_effort: Option<String>,
    /// Language for the new Bot's greeting
    #[arg(long, default_value = "en", value_parser = ["en", "zh-CN", "ja"])]
    locale: String,
}

#[derive(Debug, Args, Serialize)]
#[group(required = true, multiple = true)]
pub(super) struct UpdateBot {
    #[arg(long)]
    name: Option<String>,
    #[arg(long, allow_hyphen_values = true, conflicts_with = "clear_description")]
    description: Option<String>,
    #[arg(long)]
    clear_description: bool,
    #[arg(long)]
    client_type: Option<String>,
    #[arg(long)]
    client_key: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long, conflicts_with = "clear_reasoning_effort")]
    reasoning_effort: Option<String>,
    #[arg(long)]
    clear_reasoning_effort: bool,
    #[arg(long, value_parser = ["classic", "mochi", "cloud", "drop", "blob", "ghost", "onigiri", "egg", "pudding"])]
    avatar_shape: Option<String>,
    #[arg(long, value_parser = ["blue", "aqua", "green", "yellow", "orange", "purple", "indigo", "brown", "rose"])]
    avatar_color: Option<String>,
}

#[derive(Debug, Subcommand)]
pub(super) enum PeerCommand {
    List,
    Send {
        #[arg(long, required_unless_present = "reply_to")]
        bot_id: Option<String>,
        #[arg(long)]
        reply_to: Option<String>,
        /// Read the message from stdin when omitted
        #[arg(long, allow_hyphen_values = true)]
        message: Option<String>,
    },
}

impl PeerCommand {
    pub(super) fn request(self) -> Result<(&'static str, serde_json::Value), String> {
        match self {
            Self::List => Ok(("peer/list", serde_json::json!({}))),
            Self::Send {
                bot_id,
                reply_to,
                message,
            } => {
                let message = read_peer_text(message)?;
                Ok((
                    "peer/send",
                    serde_json::json!({ "to_bot_id": bot_id, "reply_to_id": reply_to, "message": message }),
                ))
            }
        }
    }
}

fn read_peer_text(message: Option<String>) -> Result<String, String> {
    match message {
        Some(text) => Ok(text),
        None if std::io::stdin().is_terminal() => {
            Err("Provide --message or pipe a message through stdin".into())
        }
        None => std::io::read_to_string(std::io::stdin()).map_err(|error| error.to_string()),
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum TopicCommand {
    /// Create a topic for this Bot (main Bot only)
    Create {
        #[arg(long, allow_hyphen_values = true)]
        title: String,
        #[arg(long)]
        root_message_id: Option<String>,
        /// Import messages related to the root message
        #[arg(long, requires = "root_message_id")]
        include_context: bool,
    },
    /// Change topic properties (Topic Bots can update their own topic)
    #[command(group(clap::ArgGroup::new("changes").args(["title", "status", "pinned"]).required(true).multiple(true)))]
    Update {
        #[arg(long)]
        topic_id: String,
        #[arg(long, allow_hyphen_values = true)]
        title: Option<String>,
        #[arg(long, value_parser = ["open", "archived"])]
        status: Option<String>,
        #[arg(long)]
        pinned: Option<bool>,
    },
    /// Discover topics belonging to this Bot by default
    List {
        /// Include topics from every Bot on this device
        #[arg(long, conflicts_with = "bot_id")]
        all: bool,
        /// List topics belonging to the specified Bot
        #[arg(long)]
        bot_id: Option<String>,
        #[arg(long, default_value = "open", value_parser = ["open", "todo", "archived"])]
        filter: String,
        /// Continue from next_before in the preceding page
        #[arg(long)]
        before: Option<String>,
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
    /// Replace this topic's current progress summary (reads stdin when omitted)
    SetSummary {
        #[arg(long, allow_hyphen_values = true)]
        summary: Option<String>,
    },
    Send {
        #[arg(long, required_unless_present = "to_main", conflicts_with = "to_main")]
        topic_id: Option<String>,
        #[arg(long)]
        to_main: bool,
        #[arg(long)]
        reply_to: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        message: Option<String>,
    },
}

impl TopicCommand {
    pub(super) fn request(self) -> Result<(&'static str, serde_json::Value), String> {
        let in_topic = std::env::var_os(pontia_bot::identity::TOPIC_ID_ENV).is_some();
        match self {
            Self::SetSummary { summary } => {
                let summary = match summary {
                    Some(summary) => summary,
                    None => read_message_from_stdin(
                        "Provide --summary or pipe a summary through stdin",
                    )?,
                };
                Ok(("topic/set-summary", serde_json::json!({"summary": summary})))
            }
            Self::Create { .. } if in_topic => Err("Only the main Bot can create topics".into()),
            Self::Create {
                title,
                root_message_id,
                include_context,
            } => Ok((
                "topic/create",
                serde_json::json!({ "title": title, "root_message_id": root_message_id, "include_context": include_context }),
            )),
            Self::Update {
                topic_id,
                title,
                status,
                pinned,
            } => Ok((
                "topic/update",
                serde_json::json!({ "topic_id": topic_id, "title": title, "status": status, "pinned": pinned }),
            )),
            Self::List {
                all,
                bot_id,
                filter,
                before,
                limit,
            } => Ok((
                "topic/list",
                serde_json::json!({"all":all,"bot_id":bot_id,"filter": filter, "before": before, "limit": limit}),
            )),
            Self::Send {
                topic_id,
                to_main,
                reply_to,
                message,
            } => Ok((
                "topic/send",
                serde_json::json!({
                    "topic_id": topic_id, "to_main": to_main, "reply_to_id": reply_to,
                    "message": read_peer_text(message)?,
                }),
            )),
        }
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum ChatHistoryCommand {
    /// Search chat messages across Bots on this device
    Search {
        #[arg(long, allow_hyphen_values = true)]
        query: String,
        #[arg(long)]
        before: Option<String>,
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
    /// Read the matched message and its chronological neighbors
    Context {
        #[arg(long)]
        message_id: String,
        /// Maximum messages on each side of the anchor
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(0..=50))]
        radius: u32,
    },
}

impl ChatHistory {
    pub(super) fn into_query(self) -> pontia_bot::conversation::chat_history::ChatQuery {
        use pontia_bot::conversation::chat_history::ChatQuery;
        let bot_id = self.bot_id;
        if let Some(command) = self.command {
            return match command {
                ChatHistoryCommand::Search {
                    query,
                    before,
                    limit,
                } => ChatQuery::Search {
                    bot_id,
                    query,
                    before,
                    limit,
                },
                ChatHistoryCommand::Context { message_id, radius } => ChatQuery::Context {
                    bot_id,
                    message_id,
                    radius,
                },
            };
        }
        if let Some(message_id) = self.message_id {
            return ChatQuery::Context {
                bot_id,
                message_id,
                radius: 0,
            };
        }
        let before = self.before;
        let limit = self.limit.unwrap_or(10);
        match self.topic_id {
            Some(topic_id) => ChatQuery::Topic {
                bot_id,
                topic_id,
                before,
                limit,
            },
            None => ChatQuery::Main {
                bot_id,
                before,
                limit,
            },
        }
    }
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum TodoCommand {
    Mark {
        #[arg(long)]
        message_id: String,
    },
    Resolve {
        #[arg(long)]
        message_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ThreadCommand {
    /// Attach unquoted user messages without sending a reply
    Attach {
        #[arg(long, value_name = "bmsg_id")]
        thread: String,
        #[arg(long = "message-id", required = true, num_args = 1.., value_name = "user_msg_id")]
        message_ids: Vec<String>,
    },
}

#[derive(Debug, Args)]
#[command(
    after_help = "Choose exactly one of --thread <bmsg_id> and --no-thread.\n\nExample:\n  pontia bot send-to-user --no-thread <<'EOF'\nMarkdown with `code`, $(literal text), and multiple lines.\nEOF"
)]
pub(super) struct SendToUser {
    /// Update this topic's progress summary when sending the reply
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    topic_summary: Option<String>,
    /// Reply to a message in this chat or topic
    #[arg(
        long,
        value_name = "bmsg_id",
        required_unless_present = "no_thread",
        conflicts_with = "no_thread"
    )]
    thread: Option<String>,
    /// Send an independent message
    #[arg(long)]
    no_thread: bool,
    /// Include an unquoted user continuation (repeatable)
    #[arg(long = "attach-user", value_name = "user_msg_id", num_args = 1.., conflicts_with = "no_thread")]
    attach_user_messages: Vec<String>,
    /// Mark this reply as an open todo for the user
    #[arg(long)]
    todo: bool,
    /// Close an open todo in this Bot chat with this reply (repeatable)
    #[arg(long = "resolve-todo", value_name = "ID")]
    resolve_todos: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct SendToUserRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    topic_summary: Option<String>,
    message: String,
    thread: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attach_user_messages: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    todo: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    resolve_todos: Vec<String>,
}

fn read_message_from_stdin(terminal_error: &str) -> Result<String, String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(terminal_error.into());
    }
    let mut message = String::new();
    stdin
        .read_to_string(&mut message)
        .map_err(|error| format!("Failed to read message from stdin: {error}"))?;
    if message.trim().is_empty() {
        return Err("Message from stdin must not be empty".into());
    }
    Ok(message)
}

impl SendToUser {
    pub(super) fn into_request(self) -> Result<SendToUserRequest, String> {
        for id in self
            .thread
            .iter()
            .chain(&self.attach_user_messages)
            .chain(&self.resolve_todos)
        {
            pontia_bot::messages::validate_message_id(id)?;
        }
        let message = read_message_from_stdin(
            "Message must be provided through stdin; use a pipe or a single-quoted heredoc:\n\
             pontia bot send-to-user --no-thread <<'EOF'\n\
             Complete reply text\n\
             EOF",
        )?;
        Ok(SendToUserRequest {
            topic_summary: self.topic_summary,
            message,
            thread: self.thread,
            attach_user_messages: self.attach_user_messages,
            todo: self.todo,
            resolve_todos: self.resolve_todos,
        })
    }
}

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(super) struct SessionMessages {
    #[command(subcommand)]
    command: Option<SessionMessageCommand>,
    #[command(flatten)]
    page: MessagePageArgs,
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(untagged)]
enum SessionMessageCommand {
    /// Read a UTF-8 chunk of an item's full content
    Item {
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        item_id: String,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 32768, value_parser = clap::value_parser!(u64).range(1..))]
        max_bytes: u64,
    },
}

impl SessionMessages {
    pub(super) fn query(self) -> serde_json::Value {
        match self.command {
            Some(item) => serde_json::json!(item),
            None => self.page.query(),
        }
    }
}

#[derive(Debug, Args, Serialize)]
pub(super) struct MessagePageArgs {
    /// Target Session
    #[arg(long, required = true)]
    session_id: Option<String>,
    /// Read older items, excluding the cursor item
    #[arg(long, conflicts_with = "after")]
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<String>,
    /// Read newer items, excluding the cursor item
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<String>,
    /// Maximum matching items per page
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..=100))]
    limit: u32,
    #[arg(long, default_value_t = 24576, value_parser = clap::value_parser!(u32).range(1024..=131072))]
    max_bytes: u32,
    #[arg(long = "category", default_values = ["user", "assistant", "other"], value_parser = ["user", "assistant", "other", "tool_call", "tool_result"])]
    categories: Vec<String>,
    /// Include tool calls and results in the default view
    #[arg(long, visible_alias = "all", conflicts_with = "categories")]
    #[serde(skip)]
    include_tools: bool,
}

impl MessagePageArgs {
    fn query(mut self) -> serde_json::Value {
        if self.include_tools {
            self.categories
                .extend(["tool_call".into(), "tool_result".into()]);
        }
        serde_json::json!(self)
    }
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum WorkspaceCommand {
    /// Register and activate an existing directory within a configured root
    Register {
        #[arg(long)]
        root_id: String,
        /// Path relative to the root; omit to register the root itself
        #[arg(long, default_value = "")]
        path: String,
        #[arg(long)]
        name: Option<String>,
        /// Description, at most 2,000 characters; omission preserves existing text
        #[arg(long, allow_hyphen_values = true)]
        description: Option<String>,
    },
    /// Set or clear the description without changing activation state
    Describe {
        #[arg(long)]
        workspace_id: String,
        #[arg(
            long,
            required_unless_present = "clear_description",
            conflicts_with = "clear_description",
            allow_hyphen_values = true
        )]
        description: Option<String>,
        /// Clear the description
        #[arg(long)]
        #[serde(skip)]
        clear_description: bool,
    },
}

#[derive(Debug, Args, Serialize)]
pub(super) struct MemoryContent {
    #[arg(long, value_parser = ["user", "fact", "lesson"])]
    kind: String,
    /// Complete memory text
    #[arg(long, allow_hyphen_values = true)]
    content: String,
    /// RFC 3339 event time
    #[arg(long)]
    occurred_at: Option<String>,
    /// Natural-language source description
    #[arg(long, allow_hyphen_values = true)]
    sources: Option<String>,
}

#[derive(Debug, Args, Serialize)]
pub(super) struct MemoryIds {
    /// Memory ID; repeat for up to 100 IDs
    #[arg(long = "id", alias = "memory-id", required = true)]
    ids: Vec<String>,
    /// Restrict the operation to this Workspace
    #[arg(long)]
    workspace_id: Option<String>,
}

#[derive(Debug, Args, Serialize)]
pub(super) struct MemoryEdge {
    #[arg(long)]
    memory_a_id: String,
    #[arg(long)]
    memory_b_id: String,
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum MemoryCommand {
    /// List active user memories in the current scope (Bot or Topic)
    List {},
    /// Archive a user memory (Bot or Topic)
    Delete {
        #[arg(long, alias = "memory-id")]
        id: String,
    },
    /// List unarchived memories still awaiting organization (dreaming)
    Pending {
        #[arg(long)]
        after: Option<String>,
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
    /// Mark organization complete, or leave a memory pending (dreaming)
    Organize {
        #[arg(long, alias = "memory-id")]
        id: String,
        #[arg(long, required = true, action = clap::ArgAction::Set)]
        organized: bool,
    },
    /// Create a memory (Bot or Topic) or an ordinary memory (dreaming)
    Create {
        #[command(flatten)]
        #[serde(flatten)]
        content: MemoryContent,
        #[arg(long, default_value = "normal", value_parser = ["low", "normal", "high"])]
        importance: String,
        #[arg(long)]
        workspace_id: Option<String>,
        /// Session associated with this memory, not the caller identity
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Replace memory content (user memories for Bot or Topic, other memories for dreaming); omitted sources and event time are cleared
    Update {
        #[arg(long, alias = "memory-id")]
        id: String,
        #[command(flatten)]
        #[serde(flatten)]
        content: MemoryContent,
        #[arg(long, value_parser = ["low", "normal", "high"])]
        importance: String,
    },
    /// Archive or restore a memory (user memories for Bot or Topic, other memories for dreaming)
    Archive {
        #[arg(long, alias = "memory-id")]
        id: String,
        /// true archives the memory; false restores it
        #[arg(long, required = true, action = clap::ArgAction::Set)]
        archived: bool,
    },
    /// Link two active memories (dreaming)
    Link(MemoryEdge),
    /// Remove a link between memories (dreaming)
    Unlink(MemoryEdge),
    /// Read active memories by ID without updating their usage time
    Read(MemoryIds),
    /// Search memories and chat across Bots on this device
    Search {
        #[arg(long, allow_hyphen_values = true)]
        query: String,
        #[arg(long, default_value = "all", value_parser = ["all", "memory", "chat"])]
        scope: String,
        /// Restrict chat matches to one Bot
        #[arg(long)]
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<String>,
        /// Continue from chat.next_before for older chat matches
        #[arg(long)]
        before: Option<String>,
        /// Filter chat matches by attachment type
        #[arg(long = "type", value_parser = ["all", "file", "image"])]
        #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        /// Prefer local semantic search when available, or force full-text matching
        #[arg(long, value_parser = ["auto", "semantic", "fts"])]
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[arg(long)]
        workspace_id: Option<String>,
        /// Maximum results per source (1–30)
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=30))]
        limit: u32,
    },
    /// Start read-only deep retrieval and receive an asynchronous helper reply (Bot)
    Retrieve {
        /// Question and context for the investigation
        #[arg(long, allow_hyphen_values = true)]
        message: String,
        /// Ask the helper to focus on this Workspace; does not restrict its read access
        #[arg(long)]
        workspace_id: Option<String>,
    },
    /// Read one hop of linked active memories
    Neighbors {
        #[arg(long, alias = "memory-id")]
        id: String,
        #[arg(long)]
        workspace_id: Option<String>,
        /// Cursor returned by the preceding page
        #[arg(long)]
        after: Option<String>,
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
    },
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum HelperCommand {
    /// Start a helper using an Agent Preset
    Create {
        /// Start in this active project Workspace
        #[arg(
            long,
            required_unless_present = "temporary",
            conflicts_with = "temporary"
        )]
        #[serde(skip_serializing_if = "Option::is_none")]
        workspace_id: Option<String>,
        /// Create or reuse $PONTIA_HOME/workspace/<NAME> as the working directory
        #[arg(long, value_name = "NAME")]
        #[serde(skip_serializing_if = "Option::is_none")]
        temporary: Option<String>,
        #[arg(long = "preset-id", value_name = "PRESET_ID")]
        profile_id: String,
        /// Describe what the helper is doing; shown as the Bot work status
        #[arg(long, allow_hyphen_values = true)]
        title: String,
        #[arg(long, allow_hyphen_values = true)]
        description: String,
        /// Read the message from stdin when omitted
        #[arg(long, allow_hyphen_values = true)]
        message: Option<String>,
    },
    /// List associated Sessions that have not exited, including idle helpers
    List,
    /// Send additional instructions to one of your helpers
    Send {
        #[arg(long)]
        session_id: String,
        /// Read the message from stdin when omitted
        #[arg(long, allow_hyphen_values = true)]
        message: Option<String>,
    },
    /// Transfer your helper to another conversation on this device
    #[command(group(clap::ArgGroup::new("destination").args(["bot_id", "topic_id", "to_main"]).required(true)))]
    Transfer {
        #[arg(long)]
        session_id: String,
        /// Target Bot's main conversation
        #[arg(long)]
        bot_id: Option<String>,
        /// Open Topic of any Bot
        #[arg(long)]
        topic_id: Option<String>,
        /// This Bot's main conversation
        #[arg(long)]
        to_main: bool,
        #[arg(long, allow_hyphen_values = true)]
        note: Option<String>,
    },
    /// Report to your Bot's current Session (helper only)
    #[command(
        after_help = "For multiline replies, use a single-quoted heredoc:\n  pontia bot helper reply <<'EOF'\nFirst line\nSecond line\nEOF"
    )]
    Reply {
        /// Short one-line reply. Read from stdin when omitted
        #[arg(long, allow_hyphen_values = true)]
        message: Option<String>,
    },
    /// Read status and paginated messages without affecting execution
    Check(MessagePageArgs),
    /// Start context compaction for one of your idle or interrupted helpers
    #[command(
        after_help = "Requires a client with manual compaction available. Wait for a working helper to become idle.\nAn accepted result and operation ID mean compaction was requested, not completed."
    )]
    Compact {
        #[arg(long)]
        session_id: String,
    },
    /// Exit a helper Session and release its runtime resources, retaining history
    Close {
        #[arg(long)]
        session_id: String,
    },
}

impl HelperCommand {
    pub(super) fn into_request(mut self) -> Result<serde_json::Value, String> {
        if let Self::Create { message, .. } | Self::Send { message, .. } | Self::Reply { message } =
            &mut self
            && message.is_none()
        {
            *message = Some(read_message_from_stdin(
                "Provide --message or pipe a message through stdin",
            )?);
        }
        if let Self::Check(page) = self {
            return Ok(serde_json::json!({"action":"check", "input":page.query()}));
        }
        Ok(serde_json::json!(self))
    }
}

#[derive(Debug, Subcommand, Serialize)]
#[serde(tag = "action", content = "input", rename_all = "snake_case")]
pub(super) enum DreamingCommand {
    Clarify {
        #[arg(long)]
        bot_id: String,
        #[arg(long, allow_hyphen_values = true)]
        message: String,
    },
}

#[derive(Debug, Args)]
pub(super) struct MemoryArgs {
    /// Summary and evidence for a change (required for dreaming writes)
    #[arg(long, global = true, allow_hyphen_values = true)]
    pub reason: Option<String>,
    #[command(subcommand)]
    pub command: MemoryCommand,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse_memory(args: &[&str]) -> serde_json::Value {
        let cli = crate::Cli::try_parse_from(
            ["pontia", "bot", "memory"]
                .into_iter()
                .chain(args.iter().copied()),
        )
        .unwrap();
        let crate::Command::Bot(BotCommand {
            command: BotTool::Memory(memory),
            ..
        }) = cli.command
        else {
            panic!("expected memory command")
        };
        serde_json::json!(memory.command)
    }

    #[test]
    fn memory_search_accepts_one_query() {
        let request = parse_memory(&["search", "--query", "部署 Rust"]);
        assert_eq!(request["input"]["query"], "部署 Rust");
        assert!(request["input"].get("bot_id").is_none());
        let scoped = parse_memory(&["search", "--query", "部署", "--bot-id", "b"]);
        assert_eq!(scoped["input"]["bot_id"], "b");
        assert_eq!(request["input"]["scope"], "all");
        for scope in ["all", "memory", "chat"] {
            let request = parse_memory(&["search", "--query", "部署", "--scope", scope]);
            assert_eq!(request["input"]["scope"], scope);
        }
        assert!(request["input"].get("mode").is_none());
        for mode in ["auto", "semantic", "fts"] {
            let request = parse_memory(&["search", "--query", "部署", "--mode", mode]);
            assert_eq!(request["input"]["mode"], mode);
        }
    }

    #[test]
    fn memory_read_accepts_repeatable_id_and_memory_id() {
        for flag in ["--id", "--memory-id"] {
            let request = parse_memory(&["read", flag, "a", flag, "b"]);
            assert_eq!(request["input"]["ids"], serde_json::json!(["a", "b"]));
        }
    }

    #[test]
    fn single_memory_commands_accept_id_and_memory_id() {
        for flag in ["--id", "--memory-id"] {
            for args in [
                &["delete", flag, "a"][..],
                &["organize", flag, "a", "--organized", "true"],
                &[
                    "update",
                    flag,
                    "a",
                    "--kind",
                    "fact",
                    "--content",
                    "text",
                    "--importance",
                    "normal",
                ],
                &["archive", flag, "a", "--archived", "true"],
                &["neighbors", flag, "a"],
            ] {
                assert_eq!(parse_memory(args)["input"]["id"], "a", "{args:?}");
            }
        }
    }

    #[test]
    fn transfer_requires_exactly_one_destination_and_serializes_the_note() {
        let parse = |args: &[&str]| {
            crate::Cli::try_parse_from(
                [
                    "pontia",
                    "bot",
                    "helper",
                    "transfer",
                    "--session-id",
                    "helper",
                ]
                .into_iter()
                .chain(args.iter().copied()),
            )
        };
        for (args, key, expected) in [
            (vec!["--bot-id", "b"], "bot_id", serde_json::json!("b")),
            (vec!["--topic-id", "t"], "topic_id", serde_json::json!("t")),
            (vec!["--to-main"], "to_main", serde_json::json!(true)),
        ] {
            let mut args = args;
            args.extend(["--note", "review changes"]);
            let crate::Command::Bot(BotCommand {
                command: BotTool::Helper(command),
                ..
            }) = parse(&args).unwrap().command
            else {
                panic!("expected helper command")
            };
            let request = command.into_request().unwrap();
            assert_eq!(request["action"], "transfer");
            assert_eq!(request["input"]["session_id"], "helper");
            assert_eq!(request["input"][key], expected);
            assert_eq!(request["input"]["note"], "review changes");
        }
        for args in [
            &[][..],
            &["--bot-id", "b", "--topic-id", "t"],
            &["--to-main", "--bot-id", "b"],
            &["--topic-id", "t", "--to-main"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn helper_create_send_and_reply_accept_an_optional_message() {
        for command in [
            &[
                "create",
                "--temporary",
                "task",
                "--preset-id",
                "pi",
                "--title",
                "Task",
                "--description",
                "Review",
            ][..],
            &["send", "--session-id", "helper"],
            &["reply"],
        ] {
            for expected in [None, Some("--literal")] {
                let cli = crate::Cli::try_parse_from(
                    ["pontia", "bot", "helper"]
                        .into_iter()
                        .chain(command.iter().copied())
                        .chain(expected.into_iter().flat_map(|text| ["--message", text])),
                )
                .unwrap();
                let crate::Command::Bot(BotCommand {
                    command:
                        BotTool::Helper(
                            HelperCommand::Create { message, .. }
                            | HelperCommand::Send { message, .. }
                            | HelperCommand::Reply { message },
                        ),
                    ..
                }) = cli.command
                else {
                    panic!("expected a helper command")
                };
                assert_eq!(message.as_deref(), expected);
            }
        }
    }

    #[test]
    fn chat_history_commands_parse_device_and_bot_reads() {
        for args in [
            vec![],
            vec!["--before", "m1", "--limit", "2"],
            vec!["--topic-id", "t"],
            vec!["--bot-id", "b"],
            vec!["search", "--query", "部署"],
            vec!["context", "--message-id", "m1", "--bot-id", "b"],
            vec!["--message-id", "m1"],
            vec!["context", "--message-id", "m1", "--radius", "0"],
        ] {
            let cli = crate::Cli::try_parse_from(
                ["pontia", "bot", "chat-history"].into_iter().chain(args),
            )
            .unwrap();
            let crate::Command::Bot(BotCommand {
                command: BotTool::ChatHistory(input),
                ..
            }) = cli.command
            else {
                panic!("expected chat-history")
            };
            let _ = input.into_query();
        }
        for args in [
            vec!["--query", "部署"],
            vec!["search", "--keyword", "部署"],
            vec!["--message-id", "m1", "--before", "m2"],
            vec!["--topic-id", "t", "--message-id", "m1"],
            vec!["context", "--message-id", "m1", "--radius", "51"],
            vec!["--query", "部署", "context", "--message-id", "m1"],
            vec!["--type", "file"],
            vec!["delete", "--message-id", "m1"],
        ] {
            assert!(
                crate::Cli::try_parse_from(
                    ["pontia", "bot", "chat-history"]
                        .into_iter()
                        .chain(args.clone())
                )
                .is_err(),
                "{args:?}"
            );
        }
    }
}
