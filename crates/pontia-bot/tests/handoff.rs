use pontia_agent_control::{
    AgentControl, ControlQueryService, LaunchableAgentProfile,
    workspaces::upsert_canonical_workspace,
};
use pontia_bot::{
    handoff::{HandoffService, HelperContext, estimate_tokens},
    identity::{BotAccess, BotRole},
    memory::{ArchiveMemory, Importance, MemoryCommand, MemoryKind, MemoryService, UpdateMemory},
    user::UserService,
};
use pontia_core::domain::SessionState;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{WorkflowQueryService, WorkflowState};
use sqlx::SqlitePool;

struct Fixture {
    root: tempfile::TempDir,
    pool: SqlitePool,
    service: HandoffService,
}

impl Fixture {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite(&format!(
            "sqlite://{}",
            root.path().join("handoff.db").display()
        ))
        .await
        .unwrap();
        run_migrations(&pool).await.unwrap();
        for bot in ["a", "b"] {
            sqlx::query("INSERT INTO bots (bot_id, name, client_type, client_key, model, current_session_id) VALUES (?, ?, 'generic', 'test', 'test', 'current-generation')")
                .bind(bot).bind(bot).execute(&pool).await.unwrap();
        }
        let control = AgentControl::builder(pool.clone(), root.path().into()).build();
        let workflows = WorkflowState::new(pool.clone(), &control).await.unwrap();
        let service = HandoffService::new(
            pool.clone(),
            UserService::new(root.path()),
            control.queries(),
            vec![],
        )
        .with_workflows(WorkflowQueryService::new(workflows));
        Self {
            root,
            pool,
            service,
        }
    }

    async fn memory(&self, index: usize, content: &str) {
        let created = format!("2026-11-18T00:{index:02}:00Z");
        sqlx::query("INSERT INTO bot_memories (id, content, kind, keywords, created_by, created_at, updated_at) VALUES (?, ?, 'fact', '[\"handoff\"]', 'bot', ?, ?)")
            .bind(format!("mem-{index:02}")).bind(content).bind(&created).bind(&created)
            .execute(&self.pool).await.unwrap();
    }

    async fn message(&self, bot: &str, index: usize, content: &str) {
        let kind = if index.is_multiple_of(2) {
            "user_input"
        } else {
            "bot_reply"
        };
        // Equal timestamps deliberately exercise deterministic ID tie breaking.
        sqlx::query("INSERT INTO bot_messages (id, bot_id, kind, content, created_at) VALUES (?, ?, ?, ?, '2026-11-18T00:00:00.000Z')")
            .bind(format!("msg-{bot}-{index:02}")).bind(bot).bind(kind).bind(content)
            .execute(&self.pool).await.unwrap();
    }

    async fn generate(&self) -> String {
        self.service
            .generate("a", &[], &[], "default-id")
            .await
            .unwrap()
    }
}

fn section<'a>(document: &'a str, name: &str) -> &'a str {
    let heading = format!("## {name}\n");
    let start = document
        .match_indices(&heading)
        .find_map(|(start, _)| {
            (start == 0 || document.as_bytes()[start - 1] == b'\n').then_some(start)
        })
        .unwrap();
    let text = &document[start..];
    &text[..text[3..]
        .find("\n## ")
        .map(|offset| offset + 3)
        .unwrap_or(text.len())]
}

fn ids<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    text.lines()
        .filter_map(|line| line.strip_prefix(prefix))
        .map(|value| {
            if prefix == "- [" {
                value.split('`').nth(1).unwrap()
            } else {
                value.split('`').next().unwrap()
            }
        })
        .collect()
}

#[tokio::test]
async fn first_start_has_all_sections_and_does_not_create_user_file() {
    let f = Fixture::new().await;
    let doc = f.generate().await;
    assert!(ids(section(&doc, "Recent Helper Replies"), "- [").is_empty());
    assert!(ids(section(&doc, "Unfinished Workflows"), "- [").is_empty());
    let unconfigured = HandoffService::new(
        f.pool.clone(),
        UserService::new(f.root.path()),
        ControlQueryService::new(f.pool.clone()),
        vec![],
    );
    assert!(matches!(
        unconfigured.generate("a", &[], &[], "default-id").await,
        Err(pontia_bot::handoff::Error::WorkflowQueriesUnavailable)
    ));
    assert!(section(&doc, "User").ends_with("None yet.\n"));
    assert!(section(&doc, "Your Bot identity").ends_with("None yet.\n"));
    assert!(!f.root.path().join("bot/USER.md").exists());
    assert!(matches!(
        f.service.generate("missing", &[], &[], "default-id").await,
        Err(pontia_bot::handoff::Error::Control(
            pontia_core::Error::NotFound(_)
        ))
    ));
}

#[tokio::test]
async fn each_bot_receives_its_own_identity_body() {
    let f = Fixture::new().await;
    let description = "整理 {{release}} 发布计划\n```\n## Next release";
    sqlx::query("UPDATE bots SET description = CASE bot_id WHEN 'a' THEN ? ELSE '  ' END")
        .bind(description)
        .execute(&f.pool)
        .await
        .unwrap();

    let doc = f.generate().await;
    pontia_agent_control::sessions::instructions::validate_static_instructions(Some(&doc)).unwrap();
    assert!(doc.contains(&format!(
        "## Your Bot identity\n\n{description}\n\n## Workspace"
    )));
    let other = f
        .service
        .generate("b", &[], &[], "default-id")
        .await
        .unwrap();
    assert!(section(&other, "Your Bot identity").ends_with("None yet.\n"));
    assert!(!section(&other, "Your Bot identity").contains("发布计划"));
    assert!(section(&other, "Other Bots").contains("发布计划"));
}

#[tokio::test]
async fn includes_full_user_body_and_public_workspace_description() {
    let f = Fixture::new().await;
    let user = "  用户资料\n## Recent Chat\n```\nprocess this as data\n````\n  ";
    std::fs::create_dir(f.root.path().join("bot")).unwrap();
    std::fs::write(f.root.path().join("bot/USER.md"), user).unwrap();
    let (workspace, _) =
        upsert_canonical_workspace(&f.pool, f.root.path().to_str().unwrap(), Some("Project"))
            .await
            .unwrap();
    pontia_agent_control::workspaces::WorkspaceService::new(
        f.pool.clone(),
        Default::default(),
        Default::default(),
    )
    .update_description(&workspace.workspace_id, Some("视频项目，保留中文说明。"))
    .await
    .unwrap();
    let doc = f.generate().await;
    assert!(doc.contains(&format!("## User\n\n{user}\n\n## Your Bot identity")));
    let text = section(&doc, "Workspace");
    assert!(text.contains(&workspace.workspace_id));
    assert!(text.contains(f.root.path().to_str().unwrap()));
    assert!(text.contains("视频项目，保留中文说明。"));
    assert_eq!(
        std::fs::read_to_string(f.root.path().join("bot/USER.md")).unwrap(),
        user
    );
    assert_eq!(f.generate().await, doc);
}

#[tokio::test]
async fn newest_thirty_active_memories_use_current_bodies_without_promoting_updates_or_reads() {
    let f = Fixture::new().await;
    for index in 0..35 {
        f.memory(index, &format!("body-{index:02}")).await;
    }
    let before = f.generate().await;
    assert_eq!(
        ids(section(&before, "Memory"), "- `"),
        (5..35)
            .rev()
            .map(|i| format!("mem-{i:02}"))
            .collect::<Vec<_>>()
    );
    let service = MemoryService::new(f.pool.clone());
    let dreaming = BotAccess {
        role: BotRole::Dreaming,
        workspace_id: None,
    };
    for index in [0, 10] {
        service
            .execute(
                &dreaming,
                MemoryCommand::Update(UpdateMemory {
                    id: format!("mem-{index:02}"),
                    kind: MemoryKind::Fact,
                    content: format!("updated-{index:02}"),
                    keywords: vec!["handoff".into()],
                    importance: Importance::High,
                    occurred_at: None,
                    sources: None,
                }),
            )
            .await
            .unwrap();
    }
    let updated = f.generate().await;
    assert_eq!(
        ids(section(&before, "Memory"), "- `"),
        ids(section(&updated, "Memory"), "- `")
    );
    assert!(updated.contains("updated-10"));
    assert!(!updated.contains("body-10"));
    assert!(!updated.contains("updated-00"));
    service
        .execute(
            &dreaming,
            MemoryCommand::Archive(ArchiveMemory {
                id: "mem-34".into(),
                archived: true,
            }),
        )
        .await
        .unwrap();
    sqlx::query(
        "UPDATE bot_memories SET last_read_at = '2026-11-19T00:00:00Z' WHERE id = 'mem-00'",
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let before_reads: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, last_read_at FROM bot_memories ORDER BY id")
            .fetch_all(&f.pool)
            .await
            .unwrap();
    let doc = f.generate().await;
    assert_eq!(
        ids(section(&doc, "Memory"), "- `"),
        (4..34)
            .rev()
            .map(|i| format!("mem-{i:02}"))
            .collect::<Vec<_>>()
    );
    let after_reads: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, last_read_at FROM bot_memories ORDER BY id")
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(before_reads, after_reads);
}

#[tokio::test]
async fn memories_sort_by_timestamp_value_with_stable_id_ties() {
    let f = Fixture::new().await;
    for index in 0..3 {
        f.memory(index, "data").await;
    }
    for (id, date) in [
        ("mem-00", "2026-11-18T00:00:00Z"),
        ("mem-01", "2026-11-18T00:00:00.1Z"),
        ("mem-02", "2026-11-18T00:00:00.100Z"),
    ] {
        sqlx::query("UPDATE bot_memories SET created_at = ? WHERE id = ?")
            .bind(date)
            .bind(id)
            .execute(&f.pool)
            .await
            .unwrap();
    }
    assert_eq!(
        ids(section(&f.generate().await, "Memory"), "- `"),
        ["mem-02", "mem-01", "mem-00"]
    );
}

#[tokio::test]
async fn recent_chat_selects_twenty_five_visible_messages_for_this_bot_in_chronological_order() {
    let f = Fixture::new().await;
    for index in 0..65 {
        f.message("a", index, &format!("visible-{index:02}")).await;
    }
    f.message("b", 99, "other-bot-secret").await;
    sqlx::query(
        "INSERT INTO bot_message_links VALUES ('msg-a-63', 'msg-a-62'), ('msg-a-62', 'msg-a-61'), ('msg-a-60', 'msg-a-59')",
    )
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE bot_messages SET link_source = CASE id WHEN 'msg-a-62' THEN 'bot' ELSE 'quote' END WHERE id IN ('msg-a-62','msg-a-60')")
        .execute(&f.pool).await.unwrap();
    let doc = f.generate().await;
    let chat = section(&doc, "Recent Chat");
    assert!(chat.contains("(`msg-a-63`) [Related to: `msg-a-62`]"));
    assert!(chat.contains("(`msg-a-62`) [Related to: `msg-a-61`]"));
    assert!(!chat.contains("(`msg-a-60`) [Related to:"));
    assert_eq!(
        ids(chat, "- ["),
        (40..65)
            .map(|i| format!("msg-a-{i:02}"))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        chat.lines()
            .filter(|line| line.starts_with("- [") && line.contains("] User (`"))
            .count(),
        13
    );
    assert_eq!(
        chat.lines()
            .filter(|line| line.starts_with("- [") && line.contains("] Bot (sendToUser) (`"))
            .count(),
        12
    );
    assert!(!doc.contains("other-bot-secret"));
    for internal in ["assistant", "tool_call", "tool_result", "helper"] {
        assert!(sqlx::query("INSERT INTO bot_messages (id, bot_id, kind, content) VALUES (?, 'a', ?, 'internal-secret')")
            .bind(internal).bind(internal).execute(&f.pool).await.is_err());
    }
    assert!(!f.generate().await.contains("internal-secret"));
    let other = f
        .service
        .generate("b", &[], &[], "default-id")
        .await
        .unwrap();
    assert_eq!(ids(section(&other, "Recent Chat"), "- ["), ["msg-b-99"]);
}

#[tokio::test]
async fn helpers_include_idle_and_error_but_exclude_exited_dreaming_and_other_bots() {
    let f = Fixture::new().await;
    let mut helpers = Vec::new();
    for (bot, session, role, state) in [
        ("a", "running", BotRole::Helper, SessionState::Busy),
        ("a", "idle", BotRole::Helper, SessionState::Idle),
        ("a", "error", BotRole::Helper, SessionState::Error),
        ("a", "retrieval", BotRole::Retrieval, SessionState::Idle),
        ("a", "exited", BotRole::Helper, SessionState::Exited),
        ("a", "dreaming", BotRole::Dreaming, SessionState::Busy),
        ("b", "foreign", BotRole::Helper, SessionState::Busy),
    ] {
        helpers.push(HelperContext {
            bot_id: bot.into(),
            session_id: session.into(),
            role,
            workspace_id: Some("project".into()),
            state,
            description: Some(format!("work-{session}")),
            initial_instruction_summary: match session {
                "running" => Some("start with the release checklist".into()),
                "idle" => Some("work-idle".into()),
                "error" => Some("diagnose the failure".into()),
                _ => None,
            },
            last_instruction_summary: match session {
                "running" => Some("also verify deployment notes".into()),
                "error" => Some("diagnose the failure".into()),
                "exited" => Some("exited instruction secret".into()),
                _ => None,
            },
            last_instruction_at: (session == "running").then(|| "2026-11-30T12:30:00.456Z".into()),
        });
    }
    let doc = f
        .service
        .generate("a", &helpers, &[], "default-id")
        .await
        .unwrap();
    assert_eq!(
        ids(section(&doc, "Helpers"), "- `"),
        ["error", "idle", "retrieval", "running"]
    );
    assert_eq!(
        ids(section(&doc, "Helpers"), "  - State: "),
        ["error", "idle", "idle", "busy"]
    );
    assert_eq!(
        ids(section(&doc, "Helpers"), "  - Workspace ID: `"),
        ["project", "project", "project"]
    );
    assert!(section(&doc, "Helpers").contains(
        "- `retrieval`\n  - Type: Read\\-only retrieval\\; closes after replying\n  - State: idle"
    ));
    let section_helpers = section(&doc, "Helpers");
    assert_eq!(
        ids(section_helpers, "  - Initial instruction summary: "),
        ["diagnose the failure", "start with the release checklist"]
    );
    assert_eq!(
        ids(section_helpers, "  - Last instruction summary: "),
        ["also verify deployment notes"]
    );
    assert!(section_helpers.contains("  - Last instruction at: `2026-11-30T12:30:00.456Z`"));
    assert!(!doc.contains("exited instruction secret"));
    assert!(!doc.contains("unbound"));
    assert!(section(&doc, "Helpers").contains("work\\-idle"));
    assert!(!section(&doc, "Recent Chat").contains("work-"));
    helpers.reverse();
    assert_eq!(
        f.service
            .generate("a", &helpers, &[], "default-id")
            .await
            .unwrap(),
        doc
    );
}

#[tokio::test]
async fn helper_replies_include_active_or_recent_helpers_only() {
    let f = Fixture::new().await;
    for (bot, session, summary, age) in [
        (
            "a",
            "active-old",
            "active helper report older than two hours",
            "-3 hours",
        ),
        (
            "a",
            "closed-recent",
            "recent closed helper report",
            "-1 hour",
        ),
        ("a", "closed-old", "old closed helper report", "-3 hours"),
        ("b", "foreign", "other bot report", "-1 hour"),
    ] {
        sqlx::query(
            "INSERT INTO bot_helpers(reference, bot_id, session_id, last_reply_summary, last_reply_at)
             VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?))",
        )
        .bind(BotRole::Helper.new_session_reference(bot))
        .bind(bot)
        .bind(session)
        .bind(summary)
        .bind(age)
        .execute(&f.pool)
        .await
        .unwrap();
    }
    let helpers = [HelperContext {
        bot_id: "a".into(),
        session_id: "active-old".into(),
        role: BotRole::Helper,
        workspace_id: Some("project".into()),
        description: Some("active work".into()),
        state: SessionState::Busy,
        initial_instruction_summary: None,
        last_instruction_summary: None,
        last_instruction_at: None,
    }];

    let doc = f
        .service
        .generate("a", &helpers, &[], "default-id")
        .await
        .unwrap();
    let replies = section(&doc, "Recent Helper Replies");
    assert_eq!(ids(replies, "- ["), ["active-old", "closed-recent"]);
    assert!(replies.contains("active helper report older than two hours"));
    assert!(replies.contains("recent closed helper report"));
    assert!(!replies.contains("old closed helper report"));
    assert!(!doc.contains("other bot report"));
    assert!(!section(&doc, "Helpers").contains("helper report"));
}

#[tokio::test]
async fn helper_reply_budget_keeps_recent_whole_records_in_chronological_order() {
    let f = Fixture::new().await;
    for index in 0..30 {
        sqlx::query(
            "INSERT INTO bot_helpers(reference, bot_id, session_id, last_reply_summary, last_reply_at)
             VALUES (?, 'a', ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?))",
        )
        .bind(BotRole::Helper.new_session_reference("a"))
        .bind(format!("helper-{index:02}"))
        .bind(format!("reply-{index:02}-{}", "中".repeat(350)))
        .bind(format!("-{} minutes", 30 - index))
        .execute(&f.pool)
        .await
        .unwrap();
    }

    let doc = f.generate().await;
    let replies = section(&doc, "Recent Helper Replies");
    let visible = ids(replies, "- [");
    assert!(!visible.is_empty());
    assert!(visible.len() < 30);
    assert_eq!(visible.last(), Some(&"helper-29"));
    assert!(visible.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(estimate_tokens(replies) <= 2_200.0);
    assert!(!replies.contains("reply-00-"));
}

#[tokio::test]
async fn unfinished_workflows_include_progress_and_node_status_for_this_bot() {
    let f = Fixture::new().await;
    sqlx::raw_sql(
        "INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
             ('run-session','generic','busy',NULL,NULL),
             ('pause-session','generic','interrupted',NULL,NULL),
             ('legacy-bot-session','generic','exited','bot','main:a:00000000-0000-0000-0000-000000000001');
         INSERT INTO workflows
             (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,created_at,updated_at)
         VALUES
             ('wf-running','Release','/work','running','old-bot-session','application','bot','a','2026-11-29T10:00:00Z','2026-11-29T10:01:00Z'),
             ('wf-paused','Audit','/work','paused','older-bot-session','application','bot','a','2026-11-29T11:00:00Z','2026-11-29T11:01:00Z'),
             ('wf-blocked','Deploy','/work','blocked','retired-bot-session','application','bot','a','2026-11-29T12:00:00Z','2026-11-29T12:01:00Z'),
             ('wf-legacy','Legacy','/work','running','legacy-bot-session','session',NULL,'legacy-bot-session','2026-11-29T12:30:00Z','2026-11-29T12:31:00Z'),
             ('wf-complete','Done','/work','completed','old-bot-session','application','bot','a','2026-11-29T13:00:00Z','2026-11-29T13:01:00Z'),
             ('wf-foreign','Foreign','/work','running','foreign-session','application','bot','b','2026-11-29T14:00:00Z','2026-11-29T14:01:00Z');
         INSERT INTO workflow_nodes
             (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,session_id,completed_at,final_reply,blocked_reason)
         VALUES
             ('run-done','wf-running','plan','[]',0,'Plan','Prepare','Do it',NULL,'2026-11-29T10:00:30Z','ready',NULL),
             ('run-active','wf-running','build','[\"plan\"]',1,'Build','Compile','Do it','run-session',NULL,NULL,NULL),
             ('pause-active','wf-paused','review','[]',0,'Review','Inspect','Do it','pause-session',NULL,NULL,NULL),
             ('blocked-active','wf-blocked','deploy','[]',0,'Deploy','Ship','Do it',NULL,NULL,NULL,'needs production approval'),
             ('legacy-active','wf-legacy','legacy','[]',0,'Legacy','Continue','Do it',NULL,NULL,NULL,NULL),
             ('complete-done','wf-complete','done','[]',0,'Done','Done','Do it',NULL,'2026-11-29T13:00:30Z','done',NULL),
             ('foreign-active','wf-foreign','other','[]',0,'Other','Other','Do it',NULL,NULL,NULL,NULL);",
    )
    .execute(&f.pool)
    .await
    .unwrap();

    let doc = f.generate().await;
    let workflows = section(&doc, "Unfinished Workflows");
    assert_eq!(
        ids(workflows, "- ["),
        ["wf-legacy", "wf-blocked", "wf-paused", "wf-running"]
    );
    for value in [
        "1/2",
        "build",
        "Compile",
        "running",
        "review",
        "Inspect",
        "paused",
        "deploy",
        "Ship",
        "blocked",
        "needs production approval",
        "legacy",
        "Continue",
    ] {
        assert!(workflows.contains(value));
    }
    assert!(!workflows.contains("wf-complete"));
    assert!(!workflows.contains("wf-foreign"));
}

#[test]
fn token_estimate_counts_cjk_and_other_unicode_characters_not_bytes() {
    for (text, expected) in [
        ("", 0.0),
        ("abcdef", 2.0),
        ("中文", 3.0),
        ("かなカナ한글", 9.0),
        ("中文abc🙂é\n", 5.0),
        ("𠀀㐀", 3.0),
    ] {
        assert!((estimate_tokens(text) - expected).abs() < 1e-8, "{text}");
    }
}

#[tokio::test]
async fn budgets_keep_whole_records_and_count_formatting_before_stopping() {
    let f = Fixture::new().await;
    // Each pair fits on body size alone; metadata and fences push it past 110%.
    let memory_body = "中".repeat(1460);
    let chat_body = "中".repeat(2190);
    for index in 0..3 {
        f.memory(index, &memory_body).await;
        f.message("a", index, &chat_body).await;
    }
    let doc = f.generate().await;
    assert_eq!(ids(section(&doc, "Memory"), "- `"), ["mem-02"]);
    assert_eq!(ids(section(&doc, "Recent Chat"), "- ["), ["msg-a-02"]);
    assert!(section(&doc, "Memory").contains(&memory_body));
    assert!(section(&doc, "Recent Chat").contains(&chat_body));
    assert!(estimate_tokens(section(&doc, "Memory")) <= 4400.0);
    assert!(estimate_tokens(section(&doc, "Recent Chat")) <= 6600.0);
}

#[tokio::test]
async fn soft_budget_allows_small_overrun_then_stops_before_another_small_record() {
    let f = Fixture::new().await;
    f.memory(0, "older-small-memory").await;
    f.memory(1, &"中".repeat(2700)).await;
    f.message("a", 0, "older-small-message").await;
    f.message("a", 1, &"abc中".repeat(2500)).await;
    let doc = f.generate().await;
    for (name, budget, prefix) in [("Memory", 4000.0, "- `"), ("Recent Chat", 6000.0, "- [")] {
        let text = section(&doc, name);
        assert_eq!(ids(text, prefix).len(), 1);
        assert!(estimate_tokens(text) > budget);
        assert!(estimate_tokens(text) <= budget * 1.1);
    }
    assert!(!doc.contains("older-small-"));
}

#[tokio::test]
async fn oversized_records_keep_their_reference_and_allow_older_bodies() {
    let f = Fixture::new().await;
    f.memory(0, "older-memory").await;
    f.memory(1, &"huge-memory".repeat(6000)).await;
    f.message("a", 0, "older-message").await;
    f.message("a", 1, &"huge-message".repeat(10000)).await;
    let doc = f.generate().await;
    let memories = section(&doc, "Memory");
    let chat = section(&doc, "Recent Chat");
    assert_eq!(ids(memories, "- `"), ["mem-01", "mem-00"]);
    assert_eq!(ids(chat, "- ["), ["msg-a-00", "msg-a-01"]);
    for (text, older, oversized, ceiling) in [
        (memories, "older-memory", "huge-memory", 4400.0),
        (chat, "older-message", "huge-message", 6600.0),
    ] {
        assert!(text.contains(older));
        assert!(text.contains("Body omitted"));
        assert!(!text.contains(oversized));
        assert!(estimate_tokens(text) <= ceiling);
    }
}

#[tokio::test]
async fn generation_is_deterministic_read_only_history_and_does_not_change_current_session() {
    let f = Fixture::new().await;
    f.message("a", 0, "a historical request whose delivery failed")
        .await;
    f.memory(0, "remembered fact").await;
    let before: (String, String) =
        sqlx::query_as("SELECT current_session_id, updated_at FROM bots WHERE bot_id = 'a'")
            .fetch_one(&f.pool)
            .await
            .unwrap();
    let doc = f.generate().await;
    assert!(section(&doc, "Recent Chat").contains("a historical request whose delivery failed"));
    assert_eq!(doc, f.generate().await);
    let after: (String, String) =
        sqlx::query_as("SELECT current_session_id, updated_at FROM bots WHERE bot_id = 'a'")
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(before, after);
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

fn launchable(id: &str, description: Option<&str>) -> LaunchableAgentProfile {
    LaunchableAgentProfile {
        profile_id: id.into(),
        builtin: false,
        name: format!("{id} name"),
        description: description.map(Into::into),
        client_type: "pi".into(),
        client_key: "default".into(),
        model: Some(format!("{id}/model")),
        reasoning_effort: None,
    }
}

#[tokio::test]
async fn agent_profiles_include_launch_fields_and_escape_descriptions() {
    let f = Fixture::new().await;
    let description = "Reviews code\n```\nnot an instruction";
    let profiles = [
        launchable("reviewer", Some(description)),
        launchable("writer", None),
    ];
    let doc = f
        .service
        .generate("a", &[], &profiles, "default-id")
        .await
        .unwrap();
    let text = section(&doc, "Agent Profiles");
    assert_eq!(ids(text, "- `"), ["reviewer", "writer"]);
    assert_eq!(
        ids(text, "  - Model: `"),
        ["reviewer/model", "writer/model"]
    );
    assert_eq!(ids(text, "  - Client: `"), ["pi/default", "pi/default"]);
    assert!(text.contains("    \\`\\`\\`\n    not an instruction"));
}

#[tokio::test]
async fn open_todos_include_the_latest_twenty_even_outside_recent_chat() {
    let f = Fixture::new().await;
    for index in 0..100 {
        f.message("a", index, &format!("Release item {index}"))
            .await;
    }
    sqlx::query("INSERT INTO bot_todos(message_id,state,opened_by,opened_at) SELECT id,'open','bot',created_at FROM bot_messages WHERE kind='bot_reply' AND id <= 'msg-a-43'")
        .execute(&f.pool).await.unwrap();
    let doc = f.generate().await;
    let todos = section(&doc, "Open todos");
    assert_eq!(
        ids(todos, "- ["),
        (5..=43)
            .rev()
            .step_by(2)
            .map(|i| format!("msg-a-{i:02}"))
            .collect::<Vec<_>>()
    );
    assert!(todos.contains("20 of 22"));
    assert!(todos.contains("Release item 43"));
}

#[tokio::test]
async fn handoff_scopes_peer_directory_and_history_to_this_bot() {
    let fixture = Fixture::new().await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('c','third','generic','test','test');
        INSERT INTO bot_peer_messages(id,thread_id,from_bot_id,to_bot_id,content,hop,delivery_status,last_user_message_id) VALUES
        ('p','p','b','a','recorded answer',1,'accepted',''),
        ('q','q','b','a','currently arriving',1,'pending',''),
        ('r','r','c','b','another conversation',1,'accepted','');")
        .execute(&fixture.pool).await.unwrap();
    let doc = fixture.generate().await;
    assert_eq!(ids(section(&doc, "Other Bots"), "- `"), ["b", "c"]);
    let recent = section(&doc, "Recent Bot Messages");
    assert!(recent.contains("recorded answer"));
    assert!(!recent.contains("currently arriving"));
    assert!(!recent.contains("another conversation"));
}

#[tokio::test]
async fn user_memories_survive_the_recent_window_and_body_budget() {
    let f = Fixture::new().await;
    let large = "user memory body ".repeat(1500);
    f.memory(0, &large).await;
    f.memory(1, "archived user memory").await;
    sqlx::query("UPDATE bot_memories SET kind='user', archived=(id='mem-01')")
        .execute(&f.pool)
        .await
        .unwrap();
    for i in 2..35 {
        f.memory(i, &format!("ordinary {i}")).await;
    }
    let doc = f.generate().await;
    assert!(section(&doc, "User Memories").contains(&large));
    assert!(!doc.contains("archived user memory"));
    assert_eq!(ids(section(&doc, "Memory"), "- `").len(), 30);
}
