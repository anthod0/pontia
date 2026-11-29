use std::borrow::Cow;

use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use sqlx::migrate::Migrator;

#[tokio::test]
async fn backfills_linear_dependencies_and_moves_the_activation_claim() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("./migrations")
                .iter()
                .filter(|migration| migration.version < 93)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id,failure_message)
         VALUES ('running','Run','/work','running','origin',NULL),
                ('failed','Fail','/work','failed','origin','boom');
         INSERT INTO workflow_nodes(node_id,workflow_id,step_index,title,instructions,phase)
         VALUES ('r0','running',0,'First','Do first','Build'),
                ('r1','running',1,'Second','Do second','Build'),
                ('f0','failed',0,'Failed','Fail','Build');
         UPDATE workflows SET activating_node_id='r1' WHERE workflow_id='running';",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_migrations(&pool).await.unwrap();

    let nodes: Vec<(String, String, String, bool, Option<String>)> = sqlx::query_as(
        "SELECT node_id,node_key,depends_on,activating,failure_message FROM workflow_nodes ORDER BY workflow_id,step_index",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        nodes,
        vec![
            (
                "f0".into(),
                "step_0".into(),
                "[]".into(),
                false,
                Some("boom".into())
            ),
            ("r0".into(), "step_0".into(), "[]".into(), false, None),
            (
                "r1".into(),
                "step_1".into(),
                "[\"step_0\"]".into(),
                true,
                None
            ),
        ]
    );
    let old_column_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('workflows') WHERE name IN ('activating_node_id','last_report_sequence')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_column_count, 0);
    let revisions: (i64, Option<String>, i64, i64) = sqlx::query_as(
        "SELECT definition_revision,cancelled_at,report_revision,delivered_report_revision FROM workflows WHERE workflow_id='running'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revisions, (1, None, 0, 0));
}

#[tokio::test]
async fn upgrades_an_existing_version_93_database_for_cancel_and_edit() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("./migrations")
                .iter()
                .filter(|migration| migration.version <= 93)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE _sqlx_migrations SET checksum=X'ff17030b967059c0643335a2e9006fcd02207f2954ea120c2605502a70d43356cd8e0ce7f2a178f21aa65165db6f2a78' WHERE version=69;
         UPDATE _sqlx_migrations SET checksum=X'15ff00e373fa717fa18d3c2db91807f9b87f1fe8b67f19bf10767ec6b68204f44f91396a1f081d6fda943f0f07537cad' WHERE version=92;
         UPDATE _sqlx_migrations SET checksum=X'c306786e81bb9fb970e25e7f804fd6e1305ad00881da0a5ad0289cd82dedbac95a1e0796172be4f26559258559d4735d' WHERE version=93;",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id,last_report_sequence)
         VALUES ('existing','Existing','/work','blocked','origin',1)",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_migrations(&pool).await.unwrap();

    let old_column_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('workflows') WHERE name='last_report_sequence'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_column_count, 0);
    let revisions: (i64, Option<String>, i64, i64) = sqlx::query_as(
        "SELECT definition_revision,cancelled_at,report_revision,delivered_report_revision
         FROM workflows WHERE workflow_id='existing'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revisions, (1, None, 0, 0));
}
