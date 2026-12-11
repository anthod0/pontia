use std::sync::Arc;

use pontia_agent_control::{
    AgentProfileService, UpsertAgentProfileRequest,
    client_contract::{ClientConfiguration, ClientInstructions, test_registration},
    clients::ClientRegistry,
};
use pontia_bot::{
    messages::{MessageKind, MessageService},
    records::*,
};
use pontia_core::{Error, Result};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};

struct Configuration;
impl ClientConfiguration for Configuration {
    fn private_directory_files(
        &self,
    ) -> &'static [pontia_agent_control::client_contract::LaunchFile] {
        &[pontia_agent_control::client_contract::LaunchFile {
            path: "client/settings",
            contents: "initial",
        }]
    }
    fn keys(&self) -> Vec<String> {
        vec!["a".into(), "b".into()]
    }
    fn presentation(&self, key: &str, _: &Value) -> (String, String) {
        (key.into(), key.into())
    }
    fn key(&self, _: &Value) -> Result<String> {
        Ok("a".into())
    }
    fn resolve(&self, key: &str) -> Result<Value> {
        if !self.keys().iter().any(|known| known == key) {
            return Err(Error::Domain("Unknown client key".into()));
        }
        Ok(json!({}))
    }
}

struct Profile;
impl ClientInstructions for Profile {
    fn inject_standalone_session_instructions(&self) -> bool {
        false
    }
    fn validate_instructions(&self, _: Option<&str>) -> Result<()> {
        Ok(())
    }
    fn bind(
        &self,
        input: &pontia_agent_control::client_contract::InstructionsBindingInput<'_>,
    ) -> Result<Value> {
        Ok(json!({"system": input.system_prompt}))
    }
}

struct Fixture {
    root: tempfile::TempDir,
    pool: sqlx::SqlitePool,
    bots: BotService,
    messages: MessageService,
    profiles: AgentProfileService,
    registry: ClientRegistry,
}

impl Fixture {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite(&format!(
            "sqlite://{}",
            root.path().join("records.db").display()
        ))
        .await
        .unwrap();
        run_migrations(&pool).await.unwrap();
        let settings =
            pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
                pool.clone(),
            );
        for key in ["a", "b"] {
            settings.save("generic", key, true).await.unwrap();
        }

        pontia_agent_control::client_contract::seed_model_catalog(
            &pool,
            "generic",
            "a",
            &["model-a"],
        )
        .await;
        let mut registry = ClientRegistry::default();
        let mut client = test_registration();
        client.configuration = Some(Arc::new(Configuration));
        client.instructions = Some(Arc::new(Profile));
        registry.register(client);
        Self {
            bots: BotService::new(pool.clone(), root.path(), registry.clone()),
            messages: MessageService::new(pool.clone()),
            profiles: AgentProfileService::new(
                pool.clone(),
                registry.clone(),
                Default::default(),
                root.path(),
            ),
            root,
            pool,
            registry,
        }
    }
}

fn configuration(name: &str, key: &str, model: &str) -> BotConfiguration {
    BotConfiguration {
        name: name.into(),
        description: Some(format!("{name} description")),
        avatar_shape: None,
        avatar_color: None,
        client_type: "generic".into(),
        client_key: key.into(),
        model: model.into(),
        reasoning_effort: None,
    }
}

#[tokio::test]
async fn avatar_selection_persists_across_updates_and_session_changes() {
    let f = Fixture::new().await;
    let mut input = configuration("A", "a", "model");
    input.avatar_shape = Some(AvatarShape::Mochi);
    input.avatar_color = Some(AvatarColor::Rose);
    let bot = f.bots.create(input.clone()).await.unwrap();
    assert_eq!(bot.avatar_shape, AvatarShape::Mochi);
    assert_eq!(bot.avatar_color, AvatarColor::Rose);
    input.avatar_shape = Some(AvatarShape::Onigiri);
    input.avatar_color = Some(AvatarColor::Indigo);
    f.bots.update(&bot.bot_id, input).await.unwrap();
    f.bots
        .update(&bot.bot_id, configuration("Renamed", "a", "model"))
        .await
        .unwrap();
    f.bots
        .set_current_session(&bot.bot_id, Some("next-generation"))
        .await
        .unwrap();
    let saved = f.bots.get(&bot.bot_id).await.unwrap();
    assert_eq!(saved.avatar_shape, AvatarShape::Onigiri);
    assert_eq!(saved.avatar_color, AvatarColor::Indigo);
    assert_eq!(f.bots.list().await.unwrap(), vec![saved]);
}

#[tokio::test]
async fn omitted_avatar_uses_creation_defaults() {
    let f = Fixture::new().await;
    let input = serde_json::from_value(json!({
        "name": "A", "description": null,
        "client_type": "generic", "client_key": "a", "model": "model"
    }))
    .unwrap();
    let bot = f.bots.create(input).await.unwrap();
    assert_eq!(bot.avatar_shape, AvatarShape::Classic);
    assert_eq!(bot.avatar_color, AvatarColor::Blue);
}

#[test]
fn bot_configuration_rejects_unknown_avatar_options() {
    for (field, value) in [("avatar_shape", "triangle"), ("avatar_color", "#458588")] {
        let mut input = serde_json::to_value(configuration("A", "a", "model")).unwrap();
        input[field] = json!(value);
        assert!(serde_json::from_value::<BotConfiguration>(input).is_err());
    }
}

#[tokio::test]
async fn bots_have_independent_configuration_directories_and_current_sessions() {
    let f = Fixture::new().await;
    let a = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap();
    let mut input = configuration("B", "b", "model-b");
    input.description = None;
    let b = f.bots.create(input).await.unwrap();
    assert_ne!(a.bot_id, b.bot_id);
    assert_eq!(b.description, None);
    assert_eq!(a.description.as_deref(), Some("A description"));
    assert_eq!((&a.client_key, &a.model), (&"a".into(), &"model-a".into()));
    assert_eq!((&b.client_key, &b.model), (&"b".into(), &"model-b".into()));
    assert!(a.current_session_id.is_none());
    let directory = f.bots.directory(&a.bot_id).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(directory.join("client/settings")).unwrap(),
        "initial"
    );
    assert!(
        !f.bots
            .read_only_directory()
            .await
            .unwrap()
            .join("client/settings")
            .exists()
    );
    assert!(f.bots.directory(&b.bot_id).await.unwrap().is_dir());
    assert_ne!(directory, f.bots.directory(&b.bot_id).await.unwrap());
    std::fs::write(directory.join("notes.txt"), "keep me").unwrap();
    f.bots
        .set_current_session(&a.bot_id, Some("opaque-session"))
        .await
        .unwrap();
    let renamed = f
        .bots
        .update(&a.bot_id, configuration("Renamed", "b", "model-new"))
        .await
        .unwrap();
    assert_eq!(renamed.name, "Renamed");
    assert_eq!(
        renamed.current_session_id.as_deref(),
        Some("opaque-session")
    );
    assert_eq!(directory, f.bots.directory(&a.bot_id).await.unwrap());
    assert_eq!(
        std::fs::read_to_string(directory.join("notes.txt")).unwrap(),
        "keep me"
    );
    assert_eq!(f.bots.get(&b.bot_id).await.unwrap(), b);
    assert!(
        f.bots
            .set_current_session(&a.bot_id, None)
            .await
            .unwrap()
            .current_session_id
            .is_none()
    );
    assert_eq!(f.bots.list().await.unwrap().len(), 2);
}

#[tokio::test]
async fn migration_resumes_after_partial_failure_and_preserves_both_files_verbatim() {
    let f = Fixture::new().await;
    let root = f.root.path().join("bot");
    let source = root.join("USER.md");
    let first = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap();
    let second = f
        .bots
        .create(configuration("B", "b", "model-b"))
        .await
        .unwrap();
    let first_file = root.join(first.bot_id).join("AGENTS.md");
    let second_file = root.join(second.bot_id).join("AGENTS.md");
    std::fs::write(&first_file, "Original rule").unwrap();
    std::fs::create_dir(&second_file).unwrap();
    let text = "  迁移资料\n\n- Preserve whitespace  \n";
    std::fs::write(&source, text).unwrap();

    assert!(f.bots.migrate_shared_instructions().await.is_err());
    assert_eq!(std::fs::read_to_string(&source).unwrap(), text);
    let section = format!("## Migrated shared instructions\n\n{text}");
    let combined = format!("Original rule\n\n{section}");
    assert_eq!(std::fs::read_to_string(&first_file).unwrap(), combined);
    std::fs::remove_dir(&second_file).unwrap();
    f.bots.migrate_shared_instructions().await.unwrap();
    f.bots.migrate_shared_instructions().await.unwrap();
    assert!(!source.exists());
    assert_eq!(std::fs::read_to_string(first_file).unwrap(), combined);
    assert_eq!(std::fs::read_to_string(second_file).unwrap(), section);
    assert!(f.profiles.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn shared_instructions_survive_until_the_first_bot_exists() {
    let f = Fixture::new().await;
    let root = f.root.path().join("bot");
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("USER.md");
    std::fs::write(&source, "Keep me").unwrap();
    f.bots.migrate_shared_instructions().await.unwrap();
    assert!(source.exists());
    let bot = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap();
    assert!(!source.exists());
    assert!(
        std::fs::read_to_string(root.join(bot.bot_id).join("AGENTS.md"))
            .unwrap()
            .ends_with("Keep me")
    );
}

#[tokio::test]
async fn empty_shared_instructions_leave_no_bot_file() {
    let f = Fixture::new().await;
    let bot = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap();
    let root = f.root.path().join("bot");
    let source = root.join("USER.md");
    for text in ["", " \n\t"] {
        std::fs::write(&source, text).unwrap();
        f.bots.initialize(&bot.bot_id).await.unwrap();
        assert!(!source.exists());
        assert!(!root.join(&bot.bot_id).join("AGENTS.md").exists());
    }
}

#[tokio::test]
async fn initialization_leaves_a_deleted_legacy_helper_profile_deleted() {
    let f = Fixture::new().await;
    let bot = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap();
    let legacy = format!("{}-helper", bot.bot_id);
    f.profiles
        .create(
            UpsertAgentProfileRequest {
                use_yolo: false,
                profile_id: legacy.clone(),
                name: "A helper".into(),
                description: None,
                client_type: Some("generic".into()),
                client_key: Some("a".into()),
                model: Some("model-a".into()),
                reasoning_effort: None,
                system_prompt: None,
            },
            None,
        )
        .await
        .unwrap();
    f.profiles.delete(&legacy, None).await.unwrap();
    f.bots.initialize(&bot.bot_id).await.unwrap();
    f.bots
        .update(&bot.bot_id, configuration("A", "b", "model-b"))
        .await
        .unwrap();
    assert!(f.profiles.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn filesystem_initialization_failure_can_be_retried_with_the_saved_bot_id() {
    let f = Fixture::new().await;
    let user = f.root.path().join("bot/USER.md");
    std::fs::create_dir_all(&user).unwrap();
    let error = f
        .bots
        .create(configuration("A", "a", "model-a"))
        .await
        .unwrap_err();
    let CreateError::Initialization {
        bot_id,
        source: Error::Io(_),
    } = error
    else {
        panic!("expected initialization IO failure")
    };
    assert_eq!(f.bots.list().await.unwrap().len(), 1);
    assert!(f.messages.list(&bot_id).await.unwrap().is_empty());
    std::fs::remove_dir(&user).unwrap();
    f.bots.initialize(&bot_id).await.unwrap();
    assert!(!user.exists());
    let reopened = BotService::new(f.pool.clone(), f.root.path(), f.registry.clone());
    reopened.initialize(&bot_id).await.unwrap();
    assert!(f.messages.list(&bot_id).await.unwrap().is_empty());
    assert_eq!(reopened.list().await.unwrap().len(), 1);
    assert!(f.profiles.list().await.unwrap().is_empty());
}

#[tokio::test]
async fn invalid_bot_configuration_is_rejected_before_persistence() {
    let f = Fixture::new().await;
    for input in [
        configuration(" ", "a", "model"),
        configuration("A", "missing", "model"),
        configuration("A", "a", " "),
    ] {
        assert!(matches!(
            f.bots.create(input).await,
            Err(CreateError::Rejected(_))
        ));
    }
    assert!(f.bots.list().await.unwrap().is_empty());
    assert!(!f.root.path().join("bot").exists());
}

#[tokio::test]
async fn visible_messages_are_isolated_and_ordered_across_session_changes() {
    let f = Fixture::new().await;
    let a = f
        .bots
        .create(configuration("A", "a", "model"))
        .await
        .unwrap();
    let b = f
        .bots
        .create(configuration("B", "b", "model"))
        .await
        .unwrap();
    let first = f
        .messages
        .append(&a.bot_id, MessageKind::UserInput, "first input")
        .await
        .unwrap();
    let other = f
        .messages
        .append(&b.bot_id, MessageKind::BotReply, "other Bot reply")
        .await
        .unwrap();
    f.bots
        .set_current_session(&a.bot_id, Some("next-generation"))
        .await
        .unwrap();
    let reply = f
        .messages
        .append(&a.bot_id, MessageKind::BotReply, "reply body only")
        .await
        .unwrap();
    let messages = f.messages.list(&a.bot_id).await.unwrap();
    assert_eq!(messages, [first, reply]);
    assert_eq!(f.messages.list(&b.bot_id).await.unwrap(), [other]);
    assert!(matches!(
        f.messages
            .append("missing", MessageKind::UserInput, "input")
            .await,
        Err(Error::NotFound(_))
    ));
    for kind in ["assistant", "tool", "helper"] {
        assert!(serde_json::from_value::<MessageKind>(json!(kind)).is_err());
        assert!(
            sqlx::query(
                "INSERT INTO bot_messages (id, bot_id, kind, content) VALUES (?, ?, ?, 'internal')"
            )
            .bind(kind)
            .bind(&a.bot_id)
            .bind(kind)
            .execute(&f.pool)
            .await
            .is_err()
        );
    }
}

#[tokio::test]
async fn messages_with_equal_timestamps_have_a_stable_id_order() {
    let f = Fixture::new().await;
    let bot = f
        .bots
        .create(configuration("A", "a", "model"))
        .await
        .unwrap();
    for id in ["c", "a", "b"] {
        sqlx::query("INSERT INTO bot_messages (id, bot_id, kind, content, created_at) VALUES (?, ?, 'user_input', ?, '2026-11-18T00:00:00.000Z')").bind(id).bind(&bot.bot_id).bind(id).execute(&f.pool).await.unwrap();
    }
    let messages = f.messages.list(&bot.bot_id).await.unwrap();
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.kind == MessageKind::UserInput)
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b", "c"]
    );
}

#[tokio::test]
async fn instructions_round_trip_and_stay_inside_the_registered_directory() {
    use std::{fs, os::unix::fs::symlink};
    let f = Fixture::new().await;
    let id = f
        .bots
        .create(configuration("A", "a", "model"))
        .await
        .unwrap()
        .bot_id;
    let root = f.root.path().join("bot");
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(f.bots.instructions(&id).await.unwrap(), "");
    assert!(!root.exists());
    let content = "# 指令\n\n- Keep whitespace  \n";
    f.bots
        .write_instructions(&id, content.into())
        .await
        .unwrap();
    assert_eq!(f.bots.instructions(&id).await.unwrap(), content);
    f.bots.write_instructions(&id, String::new()).await.unwrap();
    let path = root.join(&id).join("AGENTS.md");
    assert_eq!(fs::read_to_string(&path).unwrap(), "");
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("AGENTS.md");
    fs::write(&target, "private").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&target, &path).unwrap();
    for link in [&path, &root.join(&id), &root] {
        if link != &path {
            fs::remove_dir_all(link).unwrap();
            symlink(outside.path(), link).unwrap();
        }
        assert!(f.bots.instructions(&id).await.is_err());
        assert!(
            f.bots
                .write_instructions(&id, "wrong".into())
                .await
                .is_err()
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "private");
    }
}
