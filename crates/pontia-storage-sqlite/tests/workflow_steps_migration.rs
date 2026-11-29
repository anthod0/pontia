use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use sqlx::migrate::Migrator;
use std::borrow::Cow;

#[tokio::test]
async fn preserves_chain_order_submission_and_in_flight_activation() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("./migrations")
                .iter()
                .filter(|migration| migration.version < 85)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO workflows(workflow_id, title, cwd, state, initiator_session_id)
         VALUES ('w', 'Work', '/tmp', 'running', 'origin');
         INSERT INTO workflow_nodes(node_id, workflow_id, title, instructions, output,
                                    session_id, submitted_at, parent_node_id)
         VALUES ('z', 'w', 'First', 'Plan', 'plan.md', 's', 'submitted', NULL),
                ('a', 'w', 'Second', 'Review', 'review.md', NULL, NULL, 'z');
         UPDATE workflows SET activating_node_id='a' WHERE workflow_id='w';",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_migrations(&pool).await.unwrap();
    let steps: Vec<(String, i64, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT node_id, step_index, session_id, completed_at FROM workflow_nodes ORDER BY step_index",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        steps,
        [
            ("z".into(), 0, Some("s".into()), Some("submitted".into())),
            ("a".into(), 1, None, None)
        ]
    );
    let target: (String, Option<String>, String, String) = sqlx::query_as("SELECT target_kind,target_application_id,target_id,initiator_session_id FROM workflows WHERE workflow_id='w'").fetch_one(&pool).await.unwrap();
    assert_eq!(
        target,
        ("session".into(), None, "origin".into(), "origin".into())
    );
    let active: String =
        sqlx::query_scalar("SELECT activating_node_id FROM workflows WHERE workflow_id='w'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, "a");
}

#[tokio::test]
async fn idle_workflows_recover_unless_the_node_reported_a_blocker() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("./migrations")
                .iter()
                .filter(|m| m.version < 91)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(r#"INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id)
        VALUES ('waiting','Work','/work','idle','origin'), ('ready','Work','/work','idle','origin');
        INSERT INTO workflow_nodes(node_id,workflow_id,step_index,title,instructions,output,session_id)
        VALUES ('one','waiting',0,'Work','Review','one.md','s1'), ('two','ready',0,'Work','Review','two.md','s2');
        INSERT INTO workflow_events(event_id,workflow_id,sequence,event_type,payload)
        VALUES ('reason','waiting',1,'workflow.termination_requested','{"node_id":"one","reason":"missing requirements"}');"#)
        .execute(&pool).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let records: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT workflow_id,state,blocked_reason FROM workflows JOIN workflow_nodes USING(workflow_id) ORDER BY workflow_id").fetch_all(&pool).await.unwrap();
    assert_eq!(
        records,
        vec![
            ("ready".into(), "running".into(), None),
            (
                "waiting".into(),
                "blocked".into(),
                Some("missing requirements".into())
            )
        ]
    );
}
