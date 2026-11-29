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
        plain.restricted_execution = None;
        let agents = AcpAgents::new([("kiro".into(), kiro), ("plain".into(), plain)]);
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_acp::registration_with_relay(
            agents,
            root.path().join("relay"),
        ));
        let client_service = AgentClientService::new(pool.clone(), clients.clone());
        let control = AgentControl::builder(pool.clone(), root.path().to_owned())
            .clients(clients)
            .build();
        for key in ["kiro", "plain"] {
            client_service.save("acp", key, true).await.unwrap();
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
        Self {
            service: ScheduleService::new(control),
            request: CreateSchedule {
                disabled: false,
                cron_expr: "* * * * *".into(),
                profile_id: "kiro".into(),
                workspace_id: workspace.workspace_id,
                prompt: "report".into(),
                delivery_target_kind: DeliveryTargetKind::Bot,
                delivery_target_id: "bot_ops".into(),
            },
            _root: root,
        }
    }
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
    assert_eq!(view.schedule.prompt, "updated");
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
                profile_id: "plain".into(),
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
    let rows = service.list().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].profile_id, "kiro");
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
    assert_eq!(service.show(&id).await.unwrap().schedule.prompt, "report");
}
