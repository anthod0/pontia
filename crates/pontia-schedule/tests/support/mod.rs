mod client;
pub use client::{Client, reply};
use pontia_agent_control::{
    AgentControl, UpsertAgentProfileRequest, agent_clients::AgentClientService,
    clients::ClientRegistry, workspaces::upsert_canonical_workspace,
};
use pontia_schedule::{CreateSchedule, DeliveryTargetKind, ScheduleService};
use std::sync::Arc;
pub struct Fixture {
    pub service: ScheduleService,
    pub control: AgentControl,
    pub client: Arc<Client>,
    pub request: CreateSchedule,
    pub root: tempfile::TempDir,
}
impl Fixture {
    pub async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
        let client = Arc::new(Client::default());
        let mut registration = pontia_client_acp::registration();
        registration.session = Some(client.clone());
        let mut clients = ClientRegistry::default();
        clients.register(registration);
        AgentClientService::new(pool.clone(), clients.clone())
            .save("acp", "kiro", true)
            .await
            .unwrap();
        let control = AgentControl::builder(pool.clone(), root.path().into())
            .clients(clients)
            .build();
        pontia_agent_control::client_contract::seed_model_catalog(&pool, "acp", "kiro", &["test"])
            .await;
        control
            .agent_profiles()
            .create(
                UpsertAgentProfileRequest {
                    profile_id: "worker".into(),
                    name: "worker".into(),
                    description: None,
                    client_type: Some("acp".into()),
                    client_key: Some("kiro".into()),
                    model: Some("test".into()),
                    reasoning_effort: None,
                    use_yolo: false,
                    system_prompt: None,
                },
                None,
            )
            .await
            .unwrap();
        let (workspace, _) = upsert_canonical_workspace(&pool, root.path().to_str().unwrap(), None)
            .await
            .unwrap();
        let workflows = pontia_workflow::WorkflowState::new(pool.clone(), &control)
            .await
            .unwrap();
        Self {
            service: ScheduleService::new(control.clone()).with_workflows(workflows),
            control,
            client,
            root,
            request: CreateSchedule {
                kind: Default::default(),
                workflow_spec: None,
                overlap_policy: None,
                disabled: true,
                cron_expr: "* * * * *".into(),
                profile_id: Some("worker".into()),
                workspace_id: workspace.workspace_id,
                prompt: Some("daily report".into()),
                delivery_target_kind: DeliveryTargetKind::Bot,
                delivery_target_id: "ops".into(),
                delivery_topic_id: None,
            },
        }
    }
}
