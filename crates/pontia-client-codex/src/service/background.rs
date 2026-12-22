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
            use crate::runtime::CodexServerTarget;
            let observer = |target| {
                CodexObserver::for_target(&state, state.pontia_home().to_path_buf(), target)
            };
            let background = observer(CodexServerTarget::Background);
            let observer = observer(CodexServerTarget::User);
            observer.prepare().await?;
            let shutdown = state.shutdown().subscribe();
            Ok(Some(tokio::spawn(async move {
                tokio::join!(background.run(shutdown.clone()), observer.run(shutdown));
                Ok(())
            })))
        })
    }
}
