use super::*;
use crate::{DeliveryTargetKind, RunReference};
use pontia_agent_control::{
    UpsertAgentProfileRequest,
    agent_clients::AgentClientService,
    clients::ClientRegistry,
    workspaces::{WorkspaceService, upsert_canonical_workspace},
};
use pontia_client_acp::AcpAgents;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};

#[path = "../../tests/support/client.rs"]
mod client;

struct Fixture {
    service: ScheduleService,
    request: CreateSchedule,
    _root: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let kiro = AcpAgents::builtin().get("kiro").unwrap().clone();
        let mut plain = kiro.clone();
        plain.internal_execution = None;
        let agents = AcpAgents::new([("kiro".into(), kiro), ("plain".into(), plain)]);
        let mut clients = ClientRegistry::default();
        let mut registration =
            pontia_client_acp::registration_with_relay(agents, root.path().join("relay"));
        registration.session = Some(std::sync::Arc::new(client::Client::default()));
        clients.register(registration);
        let client_service = AgentClientService::new(pool.clone(), clients.clone());
        let control = AgentControl::builder(pool.clone(), root.path().to_owned())
            .clients(clients)
            .build();
        for key in ["kiro", "plain"] {
            client_service.save("acp", key, true).await.unwrap();
            pontia_agent_control::client_contract::seed_model_catalog(&pool, "acp", key, &["test"])
                .await;
            control
                .agent_profiles()
                .create(
                    UpsertAgentProfileRequest {
                        profile_id: key.into(),
                        name: key.into(),
                        description: None,
                        client_type: Some("acp".into()),
                        client_key: Some(key.into()),
                        model: Some("test".into()),
                        reasoning_effort: None,
                        use_yolo: false,
                        system_prompt: None,
                    },
                    None,
                )
                .await
                .unwrap();
        }
        let (workspace, _) = upsert_canonical_workspace(&pool, root.path().to_str().unwrap(), None)
            .await
            .unwrap();
        let workflows = pontia_workflow::WorkflowState::new(pool.clone(), &control)
            .await
            .unwrap();
        Self {
            service: ScheduleService::new(control).with_workflows(workflows),
            request: CreateSchedule {
                kind: Default::default(),
                workflow_spec: None,
                overlap_policy: None,
                disabled: false,
                cron_expr: "* * * * *".into(),
                profile_id: Some("kiro".into()),
                workspace_id: workspace.workspace_id,
                prompt: Some("report".into()),
                delivery_target_kind: DeliveryTargetKind::Bot,
                delivery_target_id: "bot_ops".into(),
                delivery_topic_id: None,
            },
            _root: root,
        }
    }
}

#[tokio::test]
async fn unavailable_topic_disables_runs_and_requires_an_explicit_enable_after_reopening() {
    let f = Fixture::new().await;
    let db = f.service.control.db();
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('bot_ops','Ops','acp','kiro','test');
        INSERT INTO bot_topics(id, bot_id, title) VALUES ('t','bot_ops','Review');").execute(&db).await.unwrap();
    let mut request = f.request;
    request.delivery_topic_id = Some("t".into());
    let id = f.service.create(request.clone()).await.unwrap();
    assert_eq!(
        f.service
            .show(&id)
            .await
            .unwrap()
            .schedule
            .delivery_target(),
        pontia_core::delivery::DeliveryTarget::bot_topic("bot_ops", "t")
    );
    sqlx::query("UPDATE bot_topics SET status='archived' WHERE id='t'")
        .execute(&db)
        .await
        .unwrap();
    assert!(f.service.create(request).await.is_err());
    assert!(f.service.trigger_now(&id, true).await.is_err());
    assert!(!f.service.show(&id).await.unwrap().schedule.enabled);
    assert!(f.service.enable(&id).await.is_err());
    assert!(f.service.run_history(&id, 1).await.unwrap().is_empty());
    sqlx::query("UPDATE bot_topics SET status='open' WHERE id='t'")
        .execute(&db)
        .await
        .unwrap();
    assert!(!f.service.show(&id).await.unwrap().schedule.enabled);
    f.service.enable(&id).await.unwrap();
    ScheduleService::disable_for_bot(&mut db.acquire().await.unwrap(), "bot_ops", Some("other"))
        .await
        .unwrap();
    assert!(f.service.show(&id).await.unwrap().schedule.enabled);
    ScheduleService::disable_for_bot(&mut db.acquire().await.unwrap(), "bot_ops", None)
        .await
        .unwrap();
    assert!(!f.service.show(&id).await.unwrap().schedule.enabled);
}

#[tokio::test]
async fn manages_definitions_and_displays_latest_slot() {
    let Fixture {
        service,
        request,
        _root,
    } = Fixture::new().await;
    let id = service.create(request.clone()).await.unwrap();
    let other = service
        .create(CreateSchedule {
            delivery_target_kind: DeliveryTargetKind::Session,
            delivery_target_id: "sess_target".into(),
            disabled: true,
            ..request
        })
        .await
        .unwrap();
    assert!(service.show(&id).await.unwrap().schedule.enabled);
    assert_eq!(service.show(&other).await.unwrap().next_run_at, None);
    service.disable(&id).await.unwrap();
    service.disable(&id).await.unwrap();
    let list = service.list().await.unwrap();
    assert_eq!((&list[0].schedule_id, &list[1].schedule_id), (&other, &id));
    assert!(!list[1].enabled);
    assert_eq!(service.show(&id).await.unwrap().next_run_at, None);
    service
        .update(
            &id,
            UpdateSchedule {
                prompt: Some("updated".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    service.enable(&id).await.unwrap();
    service.enable(&id).await.unwrap();
    let view = service.show(&id).await.unwrap();
    assert_eq!(view.schedule.prompt.as_deref(), Some("updated"));
    assert_eq!(view.schedule.delivery_target_kind, DeliveryTargetKind::Bot);
    assert_eq!(view.schedule.delivery_target_id, "bot_ops");
    assert!(view.next_run_at.unwrap().ends_with(":00.000Z"));
    assert_eq!(view.last_run, None);
    let repo = ScheduleRepository::new(service.control.db());
    let slot = RunReference::new(&id, "2026-11-30T08:01:00Z".parse().unwrap()).unwrap();
    let urn_id = id.replacen("sch_", "sch_urn:uuid:", 1);
    assert!(RunReference::new(&urn_id, slot.scheduled_for()).is_err());
    assert_eq!(RunReference::decode(&slot.encode()).unwrap(), slot);
    assert!(RunReference::decode(&format!("{id}:2026-11-30T08:01:01.000Z")).is_err());
    let winner = repo.record_run(&slot, "sess_first").await.unwrap();
    assert_eq!(winner.scheduled_for, "2026-11-30T08:01:00.000Z");
    assert_eq!(repo.record_run(&slot, "sess_other").await.unwrap(), winner);
    let previous = RunReference::new(&id, "2026-11-30T08:00:00Z".parse().unwrap()).unwrap();
    repo.record_run(&previous, "sess_previous").await.unwrap();
    assert_eq!(service.show(&id).await.unwrap().last_run, Some(winner));
    service.delete(&id).await.unwrap();
    assert!(matches!(service.show(&id).await, Err(Error::NotFound(_))));
    assert!(repo.runs(&id, 20).await.unwrap().is_empty());
}

#[tokio::test]
async fn rejects_clients_without_yolo_on_create_and_update() {
    let Fixture {
        service,
        request,
        _root,
    } = Fixture::new().await;
    let id = service.create(request.clone()).await.unwrap();
    assert!(matches!(
        service
            .create(CreateSchedule {
                profile_id: Some("plain".into()),
                ..request
            })
            .await,
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        service
            .update(
                &id,
                UpdateSchedule {
                    profile_id: Some("plain".into()),
                    ..Default::default()
                }
            )
            .await,
        Err(Error::Unsupported(_))
    ));
    let patch = SchedulePromptPatch::Session {
        prompt: Some("must not persist".into()),
        profile_id: Some("plain".into()),
    };
    assert!(matches!(
        service.update_prompts(&id, patch).await,
        Err(Error::Unsupported(_))
    ));
    let rows = service.list().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].prompt.as_deref(), Some("report"));
    assert_eq!(rows[0].profile_id.as_deref(), Some("kiro"));
}

#[tokio::test]
async fn revalidates_workspace_and_rejects_empty_updates() {
    let Fixture {
        service,
        request,
        _root,
    } = Fixture::new().await;
    let id = service.create(request.clone()).await.unwrap();
    assert!(matches!(
        service.update(&id, UpdateSchedule::default()).await,
        Err(Error::Domain(_))
    ));
    WorkspaceService::new(
        service.control.db(),
        Default::default(),
        service.control.control_changes(),
    )
    .delete_workspace(&request.workspace_id)
    .await
    .unwrap();
    assert!(matches!(
        service.create(request).await,
        Err(Error::StateConflict(_))
    ));
    assert!(matches!(
        service
            .update(
                &id,
                UpdateSchedule {
                    prompt: Some("updated".into()),
                    ..Default::default()
                }
            )
            .await,
        Err(Error::StateConflict(_))
    ));
    assert_eq!(
        service.show(&id).await.unwrap().schedule.prompt.as_deref(),
        Some("report")
    );
}

#[tokio::test]
async fn cron_and_manual_share_one_session_per_slot_and_delete_serializes_with_creation() {
    let f = Fixture::new().await;
    let id = f.service.create(f.request).await.unwrap();
    let slot = crate::scheduler::minute(Timestamp::now());
    let revision = f.service.repository.get(&id).await.unwrap().updated_at;
    let (cron, manual) = tokio::join!(
        f.service.trigger_slot(
            &id,
            slot,
            TriggerOrigin::Cron {
                updated_at: revision.clone()
            }
        ),
        f.service
            .trigger_slot(&id, slot, TriggerOrigin::Manual { force: false }),
    );
    assert_eq!(cron.unwrap().unwrap(), manual.unwrap().unwrap());
    let sessions = f
        .service
        .control
        .queries()
        .list_owned_sessions(crate::APPLICATION_ID)
        .await
        .unwrap();
    assert_eq!(sessions.len(), 1);

    let next = Timestamp::from_second(slot.as_second() + 60).unwrap();
    let (new_run, deleted) = tokio::join!(biased;
        f.service.trigger_slot(&id, next, TriggerOrigin::Cron { updated_at: revision.clone() }),
        f.service.delete(&id),
    );
    assert_ne!(new_run.unwrap().unwrap().session_id.unwrap(), sessions[0]);
    deleted.unwrap();
    assert!(f.service.repository.runs(&id, 10).await.unwrap().is_empty());
    assert!(
        f.service
            .trigger_slot(
                &id,
                next,
                TriggerOrigin::Cron {
                    updated_at: revision
                }
            )
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        f.service.trigger_now(&id, false).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn scheduler_wakes_on_enable_skips_missed_minutes_and_joins_dispatched_work() {
    use std::sync::atomic::{AtomicI64, Ordering};
    use tokio::sync::{mpsc, watch};
    let f = Fixture::new().await;
    let id = f
        .service
        .create(CreateSchedule {
            disabled: true,
            ..f.request
        })
        .await
        .unwrap();
    let start = crate::scheduler::minute(Timestamp::now()).as_second() + 60;
    let clock = Arc::new(AtomicI64::new(start));
    // Consume the notification left by create so enable is the only wakeup.
    f.service.runtime.wakeup.notified().await;
    let (sampled, mut samples) = mpsc::unbounded_channel();
    let read_clock = {
        let clock = clock.clone();
        move || {
            let seconds = clock.load(Ordering::SeqCst);
            sampled.send(()).unwrap();
            Timestamp::from_second(seconds).unwrap()
        }
    };
    let (stop, shutdown) = watch::channel(false);
    let worker = tokio::spawn(f.service.clone().run_with_clock(shutdown, read_clock));
    // Startup watermark, first check, then computation of the sleep deadline.
    for _ in 0..3 {
        samples.recv().await.unwrap();
    }
    let slot = start + 600;
    clock.store(slot, Ordering::SeqCst);
    f.service.enable(&id).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let rows = f.service.repository.runs(&id, 20).await.unwrap();
            if rows
                .iter()
                .any(|r| r.scheduled_for == utc_millis(Timestamp::from_second(slot).unwrap()))
            {
                assert_eq!(rows.len(), 1);
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    worker.await.unwrap().unwrap();
}

mod workflows;

#[tokio::test]
async fn transfers_between_bot_chats_and_rejects_unavailable_destinations() {
    let f = Fixture::new().await;
    let db = f.service.control.db();
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
        ('bot_ops','Operations','acp','kiro','test'),('review','Review','acp','kiro','test');
        INSERT INTO bot_topics(id,bot_id,title,status) VALUES
        ('first','bot_ops','First','open'),('second','bot_ops','Second','open'),
        ('third','review','Third','open'),('old','review','Old','archived');",
    )
    .execute(&db)
    .await
    .unwrap();
    let id = f.service.create(f.request).await.unwrap();
    let slot = RunReference::new(&id, "2026-11-30T08:00:00Z".parse().unwrap()).unwrap();
    let history = f
        .service
        .repository
        .record_run(&slot, "before")
        .await
        .unwrap();
    let transfer = |bot: &str, topic: Option<&str>| UpdateSchedule {
        destination: Some(crate::BotDestination {
            bot_id: bot.into(),
            topic_id: topic.map(str::to_owned),
        }),
        ..Default::default()
    };
    for (bot, topic) in [
        ("bot_ops", Some("first")),
        ("bot_ops", Some("second")),
        ("bot_ops", None),
        ("review", Some("third")),
        ("bot_ops", None),
    ] {
        f.service.update(&id, transfer(bot, topic)).await.unwrap();
        let view = f.service.show(&id).await.unwrap();
        assert_eq!(view.schedule.delivery_target_id, bot);
        assert_eq!(view.schedule.delivery_topic_id.as_deref(), topic);
        assert_eq!(view.last_run.as_ref(), Some(&history));
    }
    for (bot, topic) in [
        ("missing", None),
        ("bot_ops", Some("third")),
        ("review", Some("old")),
        ("review", Some("missing")),
    ] {
        assert!(matches!(
            f.service.update(&id, transfer(bot, topic)).await,
            Err(Error::Domain(_))
        ));
        let row = f.service.show(&id).await.unwrap().schedule;
        assert_eq!(row.delivery_target_id, "bot_ops");
        assert_eq!(row.delivery_topic_id, None);
    }
}

#[tokio::test]
async fn archived_bot_cannot_receive_new_or_manual_schedule_runs() {
    let f = Fixture::new().await;
    let db = f.service.control.db();
    let id = f.service.create(f.request.clone()).await.unwrap();
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model,archived_at) VALUES ('bot_ops','Ops','acp','kiro','test','now')").execute(&db).await.unwrap();
    f.service.disable(&id).await.unwrap();
    assert!(f.service.create(f.request).await.is_err());
    assert!(f.service.enable(&id).await.is_err());
    assert!(f.service.trigger_now(&id, true).await.is_err());
    assert!(f.service.run_history(&id, 1).await.unwrap().is_empty());
}
