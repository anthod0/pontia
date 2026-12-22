use super::CodexObserver;
use pontia_agent_control::{
    ClientServiceContext,
    client_contract::{ClientOperation, ClientService, ClientServicePhase},
};
use tokio::task::JoinHandle;

pub(crate) struct CodexBackgroundService;

impl ClientService for CodexBackgroundService {
    fn inspect_shutdown<'a>(
        &'a self,
        root: &'a std::path::Path,
        events: Option<&'a pontia_agent_control::EventIngestService>,
    ) -> ClientOperation<'a, Option<pontia_agent_control::client_contract::PreparedServiceShutdown>>
    {
        Box::pin(async move { super::shutdown::inspect(root, events).await.map(Some) })
    }

    fn phase(&self) -> ClientServicePhase {
        ClientServicePhase::Observation
    }

    fn start<'a>(
        &'a self,
        state: ClientServiceContext,
    ) -> ClientOperation<'a, Option<JoinHandle<pontia_core::Result<()>>>> {
        Box::pin(async move {
            let observer = CodexObserver::new(&state, state.pontia_home().to_path_buf());
            observer.prepare().await?;
            let shutdown = state.shutdown().subscribe();
            Ok(Some(tokio::spawn(async move {
                observer.run(shutdown).await;
                Ok(())
            })))
        })
    }
}
