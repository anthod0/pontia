use pontia_agent_control::AgentControl;
use pontia_core::{SessionMode, delivery::DeliveryTarget, domain::EventType};
use pontia_workflow::{
    OriginWorkflowRequest, WorkflowNodeDefinition, WorkflowOrigin, WorkflowQueryService,
    WorkflowScheduler, WorkflowState,
};

use crate::{
    fixture::{test_pool, wait_for_report, wait_for_state},
    test_doubles::{SequencedSessionCreator, TestAgentEvents, spawn_coordinator},
};

fn request() -> OriginWorkflowRequest {
    OriginWorkflowRequest {
        workflow_id: "wf_scheduled".into(),
        title: "Scheduled work".into(),
        cwd: "/workspace".into(),
        origin: WorkflowOrigin {
            application_id: "schedule".into(),
            reference: "sch_daily:2026-12-07T00:00:00.000Z".into(),
        },
        target: DeliveryTarget::Session {
            session_id: "origin".into(),
        },
        session_mode: Some(SessionMode::Yolo),
        nodes: [("root", vec![]), ("child", vec!["root".into()])]
            .into_iter()
            .map(|(id, depends_on)| WorkflowNodeDefinition {
                id: id.into(),
                phase: "Build".into(),
                title: id.into(),
                instructions: "Do the work".into(),
                execution_profile_id: "writer".into(),
                depends_on,
            })
            .collect(),
    }
}

#[tokio::test]
async fn root_failure_returns_the_workflow_and_delivers_its_origin_to_the_target() {
    let temp = tempfile::tempdir().unwrap();
    let pool = test_pool(&temp.path().join("failure.db")).await;
    let control = AgentControl::builder(pool.clone(), temp.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    let scheduler = WorkflowScheduler::with_services(
        state.clone(),
        SequencedSessionCreator::new([None]),
        control.session_commands(),
    );
    let id = scheduler.run_from_origin(request()).await.unwrap();
    let queries = WorkflowQueryService::new(state.clone());
    let workflows = queries.list_by_origin("schedule").await.unwrap();
    assert_eq!(workflows.len(), 1);
    assert_eq!(workflows[0].workflow_id, id);
    assert_eq!(workflows[0].initiator_session_id, None);
    assert_eq!(workflows[0].state, "failed");
    assert!(
        queries
            .list_unfinished_by_origin_prefix("schedule", "sch_daily:")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        queries
            .get_session_workflow("origin")
            .await
            .unwrap()
            .unwrap()
            .has_related_workflows
    );
    assert_eq!(
        queries
            .list_workflows(10, None, Some("origin"))
            .await
            .unwrap()[0]
            .workflow_id,
        id
    );

    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let delivery = tokio::spawn(state.run_delivery(
        crate::session_dispatcher::SessionDispatcher(control),
        shutdown,
    ));
    let report = wait_for_report(&pool, &id, "workflow.failed").await;
    assert!(
        report
            .lines()
            .any(|line| line == "Origin: schedule sch_daily")
    );
    stop.send(true).unwrap();
    delivery.await.unwrap();
}

#[tokio::test]
async fn runtime_uses_the_saved_mode_for_downstream_activations() {
    let temp = tempfile::tempdir().unwrap();
    let pool = test_pool(&temp.path().join("mode.db")).await;
    let control = AgentControl::builder(pool.clone(), temp.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    let sessions = SequencedSessionCreator::new([Some("session_root"), None]);
    let scheduler = WorkflowScheduler::with_services(
        state.clone(),
        sessions.clone(),
        control.session_commands(),
    );
    let id = scheduler.run_from_origin(request()).await.unwrap();
    let queries = WorkflowQueryService::new(state.clone());
    assert_eq!(
        queries
            .list_unfinished_by_origin_prefix("schedule", "sch_daily:")
            .await
            .unwrap()[0]
            .workflow_id,
        id
    );
    assert!(
        queries
            .list_unfinished_by_origin_prefix("schedule", "sch%daily:")
            .await
            .unwrap()
            .is_empty()
    );
    let events = TestAgentEvents::new(pool.clone(), state.clone());
    sqlx::query("UPDATE workflow_nodes SET final_reply='done', completed_at=CURRENT_TIMESTAMP WHERE workflow_id=? AND node_key='root'").bind(&id).execute(&pool).await.unwrap();
    events
        .publish("session_root", EventType::SessionExited)
        .await;
    let coordinator = spawn_coordinator(pool, sessions.clone(), events, temp.path().into());
    wait_for_state(&state, &id, "failed").await;
    let modes: Vec<_> = sessions
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request.mode)
        .collect();
    assert_eq!(modes, [SessionMode::Yolo, SessionMode::Yolo]);
    coordinator.abort();
}
