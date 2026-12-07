use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{
    EditWorkflowRequest, Error, WorkflowControlService, WorkflowNodeDefinition, WorkflowNodeUpdate,
    repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState},
};

async fn fixture(
    state: &str,
) -> (
    sqlx::SqlitePool,
    tempfile::TempDir,
    WorkflowState,
    WorkflowControlService,
) {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let mut clients = pontia_agent_control::clients::ClientRegistry::default();
    clients.register(pontia_agent_control::client_contract::test_registration());
    let control = pontia_agent_control::AgentControl::builder(pool.clone(), home.path().into())
        .clients(clients)
        .build();
    let repository = WorkflowState::new(pool.clone(), &control).await.unwrap();
    repository
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_edit".into(),
                title: "Edit workflow".into(),
                cwd: "/work".into(),
                state: state.into(),
            },
            vec![
                node("node_root", "root", &[], 0),
                node("node_implement", "implement", &["root"], 1),
                node("node_old_review", "old_review", &["implement"], 2),
            ],
        )
        .await
        .unwrap();
    sqlx::query("UPDATE workflow_nodes SET session_id='root_session', completed_at='2026-01-01T00:00:00Z', final_reply='done' WHERE node_key='root'")
        .execute(&pool)
        .await
        .unwrap();
    let service = WorkflowControlService::new(repository.clone(), &control);
    (pool, home, repository, service)
}

fn node(node_id: &str, key: &str, depends_on: &[&str], index: i64) -> CreateWorkflowNodeRecord {
    CreateWorkflowNodeRecord {
        node_id: node_id.into(),
        workflow_id: "wf_edit".into(),
        node_key: key.into(),
        depends_on: depends_on.iter().map(|value| (*value).into()).collect(),
        step_index: index,
        phase: "Build".into(),
        title: format!("{key} title"),
        instructions: format!("{key} instructions"),
        execution_profile_id: Some("coder".into()),
    }
}

fn update(id: &str) -> WorkflowNodeUpdate {
    WorkflowNodeUpdate {
        id: id.into(),
        phase: None,
        title: None,
        instructions: None,
        execution_profile_id: None,
        depends_on: None,
    }
}

fn addition(id: &str, depends_on: &[&str]) -> WorkflowNodeDefinition {
    WorkflowNodeDefinition {
        id: id.into(),
        phase: "Review".into(),
        title: format!("{id} title"),
        instructions: format!("{id} instructions"),
        execution_profile_id: "reviewer".into(),
        depends_on: depends_on.iter().map(|value| (*value).into()).collect(),
    }
}

#[tokio::test]
async fn edit_atomically_updates_adds_and_removes_unstarted_nodes() {
    let (_pool, _home, repository, service) = fixture("paused").await;
    let mut implement = update("implement");
    implement.title = Some("Revised implementation".into());
    implement.instructions = Some(String::new());
    let outcome = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![implement],
                add_nodes: vec![addition("security_review", &["implement"])],
                remove_nodes: vec!["old_review".into()],
            },
        )
        .await
        .unwrap();

    assert_eq!(outcome.definition_revision, 2);
    assert_eq!(outcome.updated, ["implement"]);
    assert_eq!(outcome.added, ["security_review"]);
    assert_eq!(outcome.removed, ["old_review"]);
    let workflow = repository.get_workflow("wf_edit").await.unwrap().unwrap();
    assert_eq!(workflow.definition_revision, 2);
    let nodes = repository.list_nodes("wf_edit").await.unwrap();
    assert_eq!(
        nodes
            .iter()
            .map(|node| node.node_key.as_str())
            .collect::<Vec<_>>(),
        ["root", "implement", "security_review"]
    );
    assert_eq!(nodes[0].session_id.as_deref(), Some("root_session"));
    assert_eq!(nodes[1].title, "Revised implementation");
    assert_eq!(nodes[1].instructions, "");
    assert_eq!(nodes[2].step_index, 3);
    assert_eq!(nodes[2].depends_on, ["implement"]);
}

#[tokio::test]
async fn invalid_candidate_graph_rolls_back_the_whole_edit() {
    let (_pool, _home, repository, service) = fixture("paused").await;
    let mut implement = update("implement");
    implement.depends_on = Some(vec!["security_review".into()]);
    let error = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![implement],
                add_nodes: vec![addition("security_review", &["implement"])],
                remove_nodes: vec!["old_review".into()],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::InvalidDefinition(_)));
    assert_eq!(
        repository
            .get_workflow("wf_edit")
            .await
            .unwrap()
            .unwrap()
            .definition_revision,
        1
    );
    let nodes = repository.list_nodes("wf_edit").await.unwrap();
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[1].depends_on, ["root"]);
}

#[tokio::test]
async fn edit_rejects_locked_nodes() {
    let (_pool, _home, _repository, service) = fixture("paused").await;
    let locked = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![update("root")],
                add_nodes: vec![],
                remove_nodes: vec![],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        locked,
        Error::Pontia(pontia_core::Error::StateConflict(_))
    ));
}

#[tokio::test]
async fn edit_rejects_stale_revisions() {
    let (_pool, _home, _repository, service) = fixture("paused").await;
    let stale = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 2,
                update_nodes: vec![],
                add_nodes: vec![],
                remove_nodes: vec![],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(stale, Error::RevisionConflict { current: 1, .. }));
}

#[tokio::test]
async fn edit_rejects_non_paused_workflows() {
    let (_pool, _home, _repository, running_service) = fixture("running").await;
    let running = running_service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![],
                add_nodes: vec![],
                remove_nodes: vec![],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        running,
        Error::Pontia(pontia_core::Error::StateConflict(_))
    ));
}

#[tokio::test]
async fn edit_rejects_invalid_operation_ids() {
    for invalid_id in [" ", "bad id", &"x".repeat(65)] {
        let (_pool, _home, _repository, service) = fixture("paused").await;
        let update_error = service
            .edit(
                "wf_edit",
                EditWorkflowRequest {
                    expected_revision: 1,
                    update_nodes: vec![update(invalid_id)],
                    add_nodes: vec![],
                    remove_nodes: vec![],
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(update_error, Error::InvalidDefinition(_)));

        let remove_error = service
            .edit(
                "wf_edit",
                EditWorkflowRequest {
                    expected_revision: 1,
                    update_nodes: vec![],
                    add_nodes: vec![],
                    remove_nodes: vec![invalid_id.into()],
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(remove_error, Error::InvalidDefinition(_)));
    }
}

#[tokio::test]
async fn edit_rejects_conflicting_operations() {
    let (_pool, _home, _repository, service) = fixture("paused").await;
    let error = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![update("implement")],
                add_nodes: vec![],
                remove_nodes: vec!["implement".into()],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::InvalidDefinition(_)));
}

#[tokio::test]
async fn edit_rejects_unknown_dependencies() {
    let (_pool, _home, _repository, service) = fixture("paused").await;
    let mut implement = update("implement");
    implement.depends_on = Some(vec!["missing".into()]);
    let error = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![implement],
                add_nodes: vec![],
                remove_nodes: vec![],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::InvalidDefinition(_)));
}

#[tokio::test]
async fn edit_can_remove_a_node_and_its_dependency_in_one_request() {
    let (_pool, _home, repository, service) = fixture("paused").await;
    let mut old_review = update("old_review");
    old_review.depends_on = Some(vec![]);
    let outcome = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![old_review],
                add_nodes: vec![],
                remove_nodes: vec!["implement".into()],
            },
        )
        .await
        .unwrap();
    assert_eq!(outcome.definition_revision, 2);
    let nodes = repository.list_nodes("wf_edit").await.unwrap();
    assert_eq!(
        nodes
            .iter()
            .map(|node| node.node_key.as_str())
            .collect::<Vec<_>>(),
        ["root", "old_review"]
    );
    assert!(nodes[1].depends_on.is_empty());
}

#[tokio::test]
async fn edit_rejects_while_any_node_is_activating() {
    let (pool, _home, _repository, service) = fixture("paused").await;
    sqlx::query("UPDATE workflow_nodes SET activating=1 WHERE node_key='implement'")
        .execute(&pool)
        .await
        .unwrap();
    let error = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![],
                add_nodes: vec![],
                remove_nodes: vec![],
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Pontia(pontia_core::Error::StateConflict(_))
    ));
}

#[tokio::test]
async fn edit_linearizes_with_resume_and_cancel() {
    let (_pool, _home, repository, service) = fixture("paused").await;
    let (edited, resumed) = tokio::join!(
        service.edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![update("implement")],
                add_nodes: vec![],
                remove_nodes: vec![],
            }
        ),
        repository.resume_workflow("wf_edit")
    );
    assert!(resumed.is_ok());
    let workflow = repository.get_workflow("wf_edit").await.unwrap().unwrap();
    assert_eq!(workflow.state, "running");
    assert_eq!(
        workflow.definition_revision,
        if edited.is_ok() { 2 } else { 1 }
    );

    let (_pool, _home, repository, service) = fixture("paused").await;
    let (edited, cancelled) = tokio::join!(
        service.edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![update("implement")],
                add_nodes: vec![],
                remove_nodes: vec![],
            }
        ),
        repository.cancel_workflow("wf_edit")
    );
    assert!(cancelled.is_ok());
    let workflow = repository.get_workflow("wf_edit").await.unwrap().unwrap();
    assert_eq!(workflow.state, "cancelled");
    assert_eq!(
        workflow.definition_revision,
        if edited.is_ok() { 2 } else { 1 }
    );
}

#[tokio::test]
async fn blocked_edit_retires_removed_and_reset_sessions_before_resume() {
    let (pool, _home, repository, service) = fixture("blocked").await;
    repository
        .create_node(node("node_sibling", "sibling", &["root"], 3))
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state) VALUES ('old_build','generic','error'), ('old_review','generic','error'), ('sibling','generic','interrupted');
        INSERT INTO turns(turn_id,session_id,state) VALUES ('paused_turn','sibling','interrupted');
        UPDATE workflow_nodes SET session_id='sibling', pause_turn_id='paused_turn' WHERE node_key='sibling';
        UPDATE workflow_nodes SET session_id='old_build', blocked_reason='build blocked' WHERE node_key='implement';
        UPDATE workflow_nodes SET session_id='old_review', blocked_reason='review blocked' WHERE node_key='old_review';")
        .execute(&pool).await.unwrap();

    assert!(matches!(
        service.send_to_node("wf_edit", "implement", "retry").await,
        Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
    ));
    assert!(matches!(
        service.resume("wf_edit").await,
        Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
    ));
    for locked in ["root", "sibling"] {
        let edit = EditWorkflowRequest {
            expected_revision: 1,
            update_nodes: vec![update(locked)],
            add_nodes: vec![],
            remove_nodes: vec![],
        };
        assert!(matches!(
            service.edit("wf_edit", edit).await,
            Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
        ));
    }
    let invalid = EditWorkflowRequest {
        expected_revision: 1,
        update_nodes: vec![],
        add_nodes: vec![],
        remove_nodes: vec!["implement".into()],
    };
    assert!(matches!(
        service.edit("wf_edit", invalid).await,
        Err(Error::InvalidDefinition(_))
    ));
    let mut reset = update("implement");
    reset.instructions = Some("Build with corrected input".into());
    let outcome = service
        .edit(
            "wf_edit",
            EditWorkflowRequest {
                expected_revision: 1,
                update_nodes: vec![reset],
                remove_nodes: vec!["old_review".into()],
                add_nodes: vec![],
            },
        )
        .await
        .unwrap();
    assert_eq!(outcome.state, "blocked");
    assert_eq!(outcome.definition_revision, 2);
    assert!(
        repository
            .get_node("node_old_review")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .get_node("node_implement")
            .await
            .unwrap()
            .is_none()
    );
    let reset = repository
        .get_node_by_key("wf_edit", "implement")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reset.instructions, "Build with corrected input");
    assert!(reset.session_id.is_none() && reset.blocked_reason.is_none());
    let exited: Vec<String> = sqlx::query_scalar(
        "SELECT session_id FROM sessions WHERE state='exited' ORDER BY session_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(exited, ["old_build", "old_review"]);
    let resumed = service.resume("wf_edit").await.unwrap();
    assert_eq!(resumed.state, "running");
    assert!(resumed.continue_sent);
}
