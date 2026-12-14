use super::*;
use crate::{OverlapPolicy, ScheduleRunRow};
use pontia_core::{SessionMode, delivery::DeliveryTarget};
use pontia_workflow::WorkflowQueryService;

impl Fixture {
    fn workflow(&self) -> CreateSchedule {
        serde_json::from_value(serde_json::json!({
            "kind": "workflow", "cron_expr": "* * * * *", "workspace_id": self.request.workspace_id,
            "delivery_target_kind": "bot", "delivery_target_id": "bot_ops",
            "workflow_spec": {"title":"Daily report","nodes":[
                {"id":"start","phase":"Write","title":"Draft","instructions":"Write","execution_profile_id":"kiro"},
                {"id":"end","phase":"Review","title":"Review","instructions":"Read","execution_profile_id":"kiro","depends_on":["start"]}
            ]}
        })).unwrap()
    }

    async fn slot(&self, id: &str, offset: i64, force: bool) -> ScheduleRunRow {
        let time = Timestamp::from_second(1_800_000_000 + 60 * offset).unwrap();
        self.service
            .trigger_slot(id, time, TriggerOrigin::Manual { force })
            .await
            .unwrap()
            .unwrap()
    }
}

#[tokio::test]
async fn single_node_steps_create_a_session_with_its_normal_defaults() {
    let f = Fixture::new().await;
    let mut spec = f.workflow().workflow_spec.unwrap();
    spec.nodes.truncate(1);
    let request = f.request.clone().with_steps(spec.clone()).unwrap();
    let id = f.service.create(request).await.unwrap();
    let row = f.service.show(&id).await.unwrap().schedule;
    assert_eq!(row.kind, ScheduleKind::Session);
    assert_eq!(row.prompt.as_deref(), Some("Write"));
    assert_eq!(row.profile_id.as_deref(), Some("kiro"));
    assert_eq!(row.workflow_spec, None);
    assert_eq!(row.overlap_policy, OverlapPolicy::Allow);

    spec.nodes[0].instructions = " \n".into();
    let request = f.request.clone().with_steps(spec).unwrap();
    assert!(matches!(
        f.service.create(request).await,
        Err(Error::Domain(_))
    ));
}

#[tokio::test]
async fn single_node_steps_validate_workflow_metadata_before_conversion() {
    let f = Fixture::new().await;
    let mut spec = f.workflow().workflow_spec.unwrap();
    spec.nodes.truncate(1);
    let valid = serde_json::to_value(spec).unwrap();
    for (pointer, value) in [
        ("/title", serde_json::json!(" ")),
        ("/nodes/0/id", serde_json::json!("bad id")),
        ("/nodes/0/phase", serde_json::json!(" ")),
        ("/nodes/0/title", serde_json::json!(" ")),
        ("/nodes/0/execution_profile_id", serde_json::json!(" ")),
        ("/nodes/0/depends_on", serde_json::json!(["start"])),
        ("/nodes/0/depends_on", serde_json::json!(["missing"])),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let spec = serde_json::from_value(invalid).unwrap();
        assert!(
            matches!(f.request.clone().with_steps(spec), Err(Error::Domain(_))),
            "{pointer}"
        );
    }
    let mut empty: WorkflowSpec = serde_json::from_value(valid).unwrap();
    empty.nodes.clear();
    let request = f.request.clone().with_steps(empty).unwrap();
    assert!(matches!(
        f.service.create(request).await,
        Err(Error::Domain(_))
    ));
}

#[tokio::test]
async fn validates_the_entire_workflow_before_saving() {
    let f = Fixture::new().await;
    let mut cyclic = f.workflow();
    cyclic.workflow_spec.as_mut().unwrap().nodes[0].depends_on = vec!["end".into()];
    assert!(matches!(
        f.service.create(cyclic).await,
        Err(Error::Domain(_))
    ));
    let mut unsupported = f.workflow();
    unsupported.workflow_spec.as_mut().unwrap().nodes[1].execution_profile_id = "plain".into();
    assert!(matches!(
        f.service.create(unsupported.clone()).await,
        Err(Error::Unsupported(_))
    ));
    assert!(f.service.list().await.unwrap().is_empty());
    let request = f.workflow();
    let id = f.service.create(request.clone()).await.unwrap();
    let patch = UpdateSchedule {
        workflow_spec: unsupported.workflow_spec,
        ..Default::default()
    };
    assert!(matches!(
        f.service.update(&id, patch).await,
        Err(Error::Unsupported(_))
    ));
    let patch = UpdateSchedule {
        kind: Some(ScheduleKind::Session),
        ..Default::default()
    };
    assert!(matches!(
        f.service.update(&id, patch).await,
        Err(Error::Domain(_))
    ));
    assert_eq!(
        f.service.show(&id).await.unwrap().schedule.workflow_spec,
        request.workflow_spec
    );

    WorkspaceService::new(
        f.service.control.db(),
        Default::default(),
        f.service.control.control_changes(),
    )
    .delete_workspace(&request.workspace_id)
    .await
    .unwrap();
    assert!(matches!(
        f.service.create(request).await,
        Err(Error::StateConflict(_))
    ));
    assert!(matches!(
        f.service.trigger_now(&id, false).await,
        Err(Error::StateConflict(_))
    ));
}

#[tokio::test]
async fn workflow_launch_preserves_origin_target_workspace_and_yolo_and_reports_progress() {
    let f = Fixture::new().await;
    let id = f.service.create(f.workflow()).await.unwrap();
    let (first, retry) = tokio::join!(f.slot(&id, 0, false), f.slot(&id, 0, true));
    assert_eq!(first, retry);
    let queries = WorkflowQueryService::new(f.service.workflow_state().unwrap().clone());
    let workflows = queries.list_by_origin(crate::APPLICATION_ID).await.unwrap();
    assert_eq!(workflows.len(), 1);
    let wf = &workflows[0];
    assert_eq!(first.workflow_id.as_ref(), Some(&wf.workflow_id));
    assert_eq!(
        wf.origin_ref.as_ref().unwrap(),
        &format!("{id}:{}", first.scheduled_for)
    );
    assert_eq!(wf.cwd, f._root.path().to_str().unwrap());
    assert_eq!(wf.session_mode, Some(SessionMode::Yolo));
    assert_eq!(
        queries.delivery_target(&wf.workflow_id).await.unwrap(),
        Some(DeliveryTarget::Application {
            application_id: "bot".into(),
            target_id: "bot_ops".into()
        })
    );
    let run = f.service.list_runs(&id, 1).await.unwrap().pop().unwrap();
    let progress = run.workflow_progress.unwrap();
    assert_eq!(progress.state, "running");
    assert_eq!((progress.completed, progress.total), (0, 2));
    assert!(run.session_id.is_none());
}

#[tokio::test]
async fn transferred_workflow_launches_at_its_new_destination_and_keeps_the_previous_run() {
    let f = Fixture::new().await;
    let id = f.service.create(f.workflow()).await.unwrap();
    let previous = f.slot(&id, 0, false).await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('review','Review','acp','kiro','test');
        INSERT INTO bot_topics(id,bot_id,title) VALUES ('weekly','review','Weekly');")
        .execute(&f.service.control.db()).await.unwrap();
    f.service
        .update(
            &id,
            UpdateSchedule {
                destination: Some(crate::BotDestination {
                    bot_id: "review".into(),
                    topic_id: Some("weekly".into()),
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let next = f.slot(&id, 1, true).await;
    let workflows = WorkflowQueryService::new(f.service.workflow_state().unwrap().clone());
    assert_eq!(
        workflows
            .delivery_target(next.workflow_id.as_ref().unwrap())
            .await
            .unwrap(),
        Some(DeliveryTarget::bot_topic("review", "weekly"))
    );
    assert_eq!(
        f.service.run_history(&id, 2).await.unwrap(),
        vec![next, previous]
    );
}

#[tokio::test]
async fn overlap_is_scoped_to_one_schedule_and_force_can_run_a_skipped_slot_once() {
    let f = Fixture::new().await;
    let id = f.service.create(f.workflow()).await.unwrap();
    let other = f.service.create(f.workflow()).await.unwrap();
    let first = f.slot(&id, 0, false).await.workflow_id.unwrap();
    let independent = f.slot(&other, 0, false).await.workflow_id.unwrap();
    let skipped = f.slot(&id, 1, false).await;
    assert_eq!(skipped.skip_reason.as_deref(), Some("overlap_active"));
    assert!(skipped.workflow_id.is_none());
    assert_eq!(f.slot(&id, 1, false).await, skipped);
    let forced = f.slot(&id, 1, true).await;
    assert_eq!(forced.run_id, skipped.run_id);
    assert!(forced.skip_reason.is_none());
    assert_eq!(f.slot(&id, 1, true).await, forced);

    f.service
        .update(
            &id,
            UpdateSchedule {
                overlap_policy: Some(OverlapPolicy::Allow),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let allowed = f.slot(&id, 2, false).await.workflow_id.unwrap();
    f.service
        .update(
            &id,
            UpdateSchedule {
                overlap_policy: Some(OverlapPolicy::CancelPrevious),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let latest = f.slot(&id, 3, false).await.workflow_id.unwrap();
    for id in [first, forced.workflow_id.unwrap(), allowed] {
        assert_eq!(
            f.service
                .workflow_progress(&id)
                .await
                .unwrap()
                .unwrap()
                .state,
            "cancelled"
        );
    }
    for id in [latest, independent] {
        assert_eq!(
            f.service
                .workflow_progress(&id)
                .await
                .unwrap()
                .unwrap()
                .state,
            "running"
        );
    }
}

#[tokio::test]
async fn recovery_links_interrupted_workflows_and_leaves_running_workflows_active() {
    let f = Fixture::new().await;
    let mut request = f.workflow();
    request.overlap_policy = Some(OverlapPolicy::Allow);
    let id = f.service.create(request).await.unwrap();
    let running = f.slot(&id, 0, false).await.workflow_id.unwrap();
    // Interrupt launch after the workflow definition commits and before it starts.
    let db = f.service.control.db();
    sqlx::query(
        "CREATE TRIGGER interrupt_start BEFORE UPDATE OF state ON workflows
        WHEN OLD.state='pending' AND NEW.state='running' BEGIN SELECT RAISE(FAIL,'interrupt'); END",
    )
    .execute(&db)
    .await
    .unwrap();
    assert!(f.service.trigger_now(&id, false).await.is_err());
    sqlx::query("DELETE FROM schedule_runs")
        .execute(&db)
        .await
        .unwrap();
    f.service.recover().await.unwrap();
    f.service.recover().await.unwrap();
    let runs = f.service.list_runs(&id, 10).await.unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        let expected = if run.workflow_id.unwrap() == running {
            "running"
        } else {
            "failed"
        };
        assert_eq!(run.workflow_progress.unwrap().state, expected);
    }
}

#[tokio::test]
async fn session_overlap_policies_apply_to_live_sessions_only() {
    let f = Fixture::new().await;
    let id = f.service.create(f.request.clone()).await.unwrap();
    assert_eq!(
        f.service.show(&id).await.unwrap().schedule.overlap_policy,
        OverlapPolicy::Allow
    );
    let first = f.slot(&id, 0, false).await.session_id.unwrap();
    f.service
        .update(
            &id,
            UpdateSchedule {
                overlap_policy: Some(OverlapPolicy::Skip),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        f.slot(&id, 1, false).await.skip_reason.as_deref(),
        Some("overlap_active")
    );
    f.service
        .control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &first,
            None,
            pontia_agent_control::PontiaEventSource::ExternalApi,
            "acp",
            pontia_agent_control::PontiaEventType::SessionExited,
            serde_json::json!({"reason":"done"}),
        ))
        .await
        .unwrap();
    let next = f.slot(&id, 2, false).await.session_id.unwrap();
    assert_ne!(next, first);
    f.service
        .update(
            &id,
            UpdateSchedule {
                overlap_policy: Some(OverlapPolicy::CancelPrevious),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_ne!(f.slot(&id, 3, false).await.session_id.unwrap(), next);
}

#[tokio::test]
async fn prompt_edits_merge_by_id_and_reject_invalid_batches_atomically() {
    use serde_json::json;
    let f = Fixture::new().await;
    let request = f.workflow();
    let mut expected = request.workflow_spec.clone().unwrap();
    let id = f.service.create(request).await.unwrap();
    let edit = |nodes| {
        f.service
            .update_prompts(&id, serde_json::from_value(json!({"nodes":nodes})).unwrap())
    };
    let (draft, review) = tokio::join!(
        edit(json!([{"id":"start","instructions":"  **Draft**\n"}])),
        edit(json!([{"id":"end","instructions":"Check"}]))
    );
    draft.unwrap();
    review.unwrap();
    expected.nodes[0].instructions = "  **Draft**\n".into();
    expected.nodes[1].instructions = "Check".into();
    for invalid in [
        json!([]),
        json!([{"id":"end"}]),
        json!([{"id":"start","instructions":"X"},{"id":"end","instructions":" \n"}]),
        json!([{"id":"missing","instructions":"X"}]),
        json!([{"id":"end","instructions":"X"},{"id":"end","instructions":"Y"}]),
    ] {
        assert!(matches!(edit(invalid).await, Err(Error::Domain(_))));
    }
    for profile in ["missing", "plain"] {
        let result = edit(
            json!([{"id":"start","instructions":"X"},{"id":"end","execution_profile_id":profile}]),
        )
        .await;
        assert!(matches!(
            result,
            Err(Error::NotFound(_) | Error::Unsupported(_))
        ));
    }
    assert_eq!(
        f.service.show(&id).await.unwrap().schedule.workflow_spec,
        Some(expected)
    );
}

#[tokio::test]
async fn prompt_edits_only_affect_future_workflow_launches() {
    let f = Fixture::new().await;
    let id = f.service.create(f.workflow()).await.unwrap();
    let previous = f.slot(&id, 0, false).await.workflow_id.unwrap();
    let patch = serde_json::from_value(serde_json::json!({"nodes":[
        {"id":"end","instructions":"Check"},
        {"id":"start","instructions":"Draft"}
    ]}))
    .unwrap();
    f.service.update_prompts(&id, patch).await.unwrap();
    let next = f.slot(&id, 1, true).await.workflow_id.unwrap();
    let queries = WorkflowQueryService::new(f.service.workflow_state().unwrap().clone());
    for (workflow, expected) in [(previous, ["Write", "Read"]), (next, ["Draft", "Check"])] {
        let view = queries.get_workflow(&workflow).await.unwrap().unwrap();
        assert_eq!(
            view.nodes
                .iter()
                .map(|node| node.instructions.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}
