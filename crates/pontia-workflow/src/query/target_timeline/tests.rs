use pontia_agent_control::queries::TimePage;
use pontia_core::delivery::DeliveryTarget;

use super::WorkflowQueryService;

#[tokio::test]
async fn target_timeline_pages_in_both_directions_and_isolates_targets() {
    let home = tempfile::tempdir().expect("Pontia home");
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .expect("connect database");
    pontia_storage_sqlite::run_migrations(&pool)
        .await
        .expect("run migrations");
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), home.path().to_path_buf())
            .build();
    let state = crate::WorkflowState::new(pool.clone(), &control)
        .await
        .expect("create workflow state");
    sqlx::raw_sql(
        r#"INSERT INTO workflows
            (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,created_at)
        VALUES
            ('wf_a','A','/work','running','origin','application','bot','a','2026-11-20T00:00:00.001Z'),
            ('wf_b','B','/work','running','origin','application','bot','a','2026-11-20T00:00:00.002Z'),
            ('wf_c','C','/work','running','origin','application','bot','a','2026-11-20T00:00:00.002999Z'),
            ('wf_other','Other','/work','running','origin','application','bot','b','2026-11-20T00:00:00.003Z'),
            ('wf_session','Session','/work','running','origin','session',NULL,'a','2026-11-20T00:00:00.004Z');"#,
    )
    .execute(&pool)
    .await
    .expect("seed workflows");
    let service = WorkflowQueryService::new(state);
    let target = DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: "a".into(),
    };

    let latest = service
        .target_workflow_timeline_page(&target, TimePage::Latest, 2)
        .await
        .expect("latest page");
    assert_eq!(
        latest
            .iter()
            .map(|row| row.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["wf_c", "wf_b"]
    );
    assert_eq!(latest[0].timeline_ms, latest[1].timeline_ms);

    let backward = service
        .target_workflow_timeline_page(
            &target,
            TimePage::Before(latest[0].timeline_ms, &latest[0].workflow_id),
            3,
        )
        .await
        .expect("backward page");
    assert_eq!(
        backward
            .iter()
            .map(|row| row.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["wf_b", "wf_a"]
    );

    let forward = service
        .target_workflow_timeline_page(
            &target,
            TimePage::After(backward[1].timeline_ms, &backward[1].workflow_id),
            3,
        )
        .await
        .expect("forward page");
    assert_eq!(
        forward
            .iter()
            .map(|row| row.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["wf_b", "wf_c"]
    );
    assert!(
        service
            .target_workflow_timeline_entry(&target, "wf_other")
            .await
            .expect("foreign lookup")
            .is_none()
    );
    assert_eq!(
        service
            .target_workflow_timeline_entry(&target, "wf_b")
            .await
            .expect("owned lookup")
            .expect("owned workflow")
            .title,
        "B"
    );
}
