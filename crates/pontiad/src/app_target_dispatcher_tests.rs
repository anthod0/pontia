use super::*;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{WorkflowState, repository::CreateWorkflowRecord};

#[tokio::test]
async fn routes_bound_targets_after_the_initiating_bot_session_exits() {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let mut clients = pontia_clients::registration();
    clients.register(pontia_agent_control::client_contract::test_registration());
    let control = AgentControl::builder(pool.clone(), home.path().into())
        .clients(clients)
        .build();
    let dispatcher = AppTargetDispatcher {
        bots: ConversationService::new(control.clone(), Some(home.path().into()), vec![]),
        control: control.clone(),
    };
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
        ('old','pi','busy','bot','main:bot_a:00000000-0000-0000-0000-000000000002'), ('new','pi','busy','bot','main:bot_a:00000000-0000-0000-0000-000000000003'),
        ('helper','pi','busy','bot','helper:bot_a:00000000-0000-0000-0000-000000000001'), ('ordinary','pi','busy',NULL,NULL),
        ('topic','pi','busy','bot','topic:bot_a:t:00000000-0000-0000-0000-000000000004');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES ('bot_a','A','pi','pi','test','old');")
        .execute(&pool).await.unwrap();
    let workflows = WorkflowState::new(pool.clone(), &control)
        .await
        .unwrap()
        .with_application_target(pontia_bot::conversation::workflow_delivery_target);
    for origin in ["old", "helper", "ordinary", "topic"] {
        workflows
            .create_workflow(CreateWorkflowRecord {
                workflow_id: origin.into(),
                initiator_session_id: Some(origin.into()),
                title: origin.into(),
                cwd: "/work".into(),
                state: "running".into(),
            })
            .await
            .unwrap();
        if origin == "old" {
            sqlx::query("INSERT INTO workflow_nodes(node_id,workflow_id,step_index,title,instructions,blocked_reason) VALUES ('node','old',0,'Build','Work','missing approval')")
                .execute(&pool).await.unwrap();
            workflows.finish_blocked_node(origin, "node").await.unwrap();
        } else {
            workflows.complete_workflow(origin).await.unwrap();
        }
    }
    // Recover pending Topic reports from each terminal or blocked state.
    for state in ["failed", "blocked", "cancelled"] {
        sqlx::query("INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,report_revision) VALUES (?,?, '/work', ?, 'topic','application','bot_topic','bot_a:t',1)")
            .bind(state).bind(state).bind(state).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql("UPDATE bots SET current_session_id='new';
        UPDATE sessions SET state='exited' WHERE session_id IN ('old','topic');
        INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('t','bot_a','Review','topic:bot_a:t:00000000-0000-0000-0000-000000000005');
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) SELECT 'topic-next','generic','busy','bot',session_ref FROM bot_topics WHERE id='t';")
        .execute(&pool).await.unwrap();
    for session_id in ["old", "missing"] {
        assert_eq!(
            dispatcher
                .dispatch(
                    &DeliveryTarget::Session {
                        session_id: session_id.into()
                    },
                    "failed"
                )
                .await,
            DeliveryOutcome::PermanentFailure
        );
    }
    sqlx::query("INSERT INTO bot_topics(id, bot_id, title, status) VALUES ('archived','bot_a','Archived','archived')")
        .execute(&pool).await.unwrap();
    for topic in ["archived", "missing"] {
        assert_eq!(
            dispatcher
                .dispatch(&DeliveryTarget::bot_topic("bot_a", topic), "result")
                .await,
            DeliveryOutcome::PermanentFailure
        );
    }
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let delivery = tokio::spawn(workflows.run_delivery(dispatcher, shutdown));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let settled: i64 =
                sqlx::query_scalar("SELECT count(*) FROM workflows WHERE delivered_report_revision = report_revision AND report_revision > 0")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            if settled == 7 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    delivery.await.unwrap();
    let messages: Vec<(String, String)> =
        sqlx::query_as("SELECT session_id,input_summary FROM inbox_messages ORDER BY session_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(messages.len(), 7, "{messages:?}");
    for ((recipient, input), (expected, origin)) in messages.iter().zip([
        ("helper", "helper"),
        ("new", "old"),
        ("ordinary", "ordinary"),
    ]) {
        assert_eq!(recipient, expected);
        if recipient == "new" {
            assert!(
                input.contains("(old): workflow.blocked") && input.contains("missing approval")
            );
        } else {
            assert!(input.contains(&format!("({origin}): workflow.completed")));
        }
    }
    for (workflow, state) in [
        ("topic", "completed"),
        ("blocked", "blocked"),
        ("failed", "failed"),
        ("cancelled", "cancelled"),
    ] {
        assert!(
            messages
                .iter()
                .any(|(recipient, input)| recipient == "topic-next"
                    && input.contains(&format!("({workflow}): workflow.{state}")))
        );
    }
}

#[test]
fn classifies_dispatch_results() {
    use DeliveryOutcome::*;
    for (result, expected) in [
        (Ok(true), Delivered),
        (Ok(false), PermanentFailure),
        (Err(Error::ControlUnknown(String::new())), Uncertain),
        (
            Err(Error::Conflict {
                code: "topic_archived",
                message: String::new(),
            }),
            PermanentFailure,
        ),
        (Err(Error::NotFound(String::new())), PermanentFailure),
        (Err(Error::Domain(String::new())), PermanentFailure),
        (Err(Error::Unsupported(String::new())), PermanentFailure),
        (
            Err(Error::InvalidConfig {
                key: "key",
                message: String::new(),
            }),
            PermanentFailure,
        ),
        (
            Err(Error::Conflict {
                code: "busy",
                message: String::new(),
            }),
            RetryableFailure,
        ),
        (Err(Error::Unavailable(String::new())), RetryableFailure),
    ] {
        assert_eq!(delivery_outcome(result), expected);
    }
}

#[tokio::test]
async fn trigger_engine_delivers_to_session_and_joins_on_shutdown() {
    use pontia_trigger::{
        CreateTrigger, TriggerService,
        sampler::{LoadSampler, SystemLoadSample, Task},
    };
    struct BusyHost;
    impl LoadSampler for BusyHost {
        fn sample<'a>(&'a self, _: Option<&'a str>) -> Task<'a, SystemLoadSample> {
            Box::pin(async {
                Ok(SystemLoadSample {
                    cpu_percent: 95.,
                    ..Default::default()
                })
            })
        }
    }
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('s','pi','busy')")
        .execute(&pool)
        .await
        .unwrap();
    let control = AgentControl::builder(pool.clone(), home.path().into())
        .clients(pontia_clients::registration())
        .build();
    let dispatcher = AppTargetDispatcher {
        bots: ConversationService::new(control.clone(), Some(home.path().into()), vec![]),
        control,
    };
    let service = TriggerService::with_sampler(pool.clone(), std::sync::Arc::new(BusyHost));
    let mut tasks = crate::BackgroundTasks::default();
    let (stop, rx) = tokio::sync::watch::channel(false);
    tasks.spawn(service.clone().run_engine(dispatcher, rx));
    let id = service
        .create(CreateTrigger {
            name: "CPU".into(),
            source_config: serde_json::json!({"cpu_percent":90,"sustain_sec":0}),
            action_config: Default::default(),
            target: DeliveryTarget::Session {
                session_id: "s".into(),
            },
            disabled: false,
            poll_interval_sec: None,
            cooldown_sec: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if service
                .events(&id, 1, None)
                .await
                .unwrap()
                .first()
                .is_some_and(|e| e.delivery_status == "delivered")
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        stop.send(true).unwrap();
        tasks.join().await.unwrap();
    })
    .await
    .unwrap();
    let input: String =
        sqlx::query_scalar("SELECT input_summary FROM inbox_messages WHERE session_id='s'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(input.contains("\n\nTrigger fired: CPU"));
    assert!(input.contains("Current snapshot:\n- CPU: 95.0%"));
    assert!(!input.contains("UNTRUSTED MESSAGE"));
    assert!(
        input.starts_with(&format!(r#"<source type="trigger" trigger_id="{id}""#)),
        "{input}"
    );
}
