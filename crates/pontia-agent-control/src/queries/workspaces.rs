use pontia_core::error::{Error, Result};
use pontia_storage_sqlite::repositories::workspaces::SqliteWorkspaceRepository;

use super::ControlQueryService;
use crate::views::workspaces::{
    WorkspaceAvailability, WorkspaceCheckFailure, WorkspaceView, row_to_view,
};
use crate::workspaces::availability::check_workspace_availability;

impl ControlQueryService {
    pub async fn list_workspaces(&self) -> Result<Vec<WorkspaceView>> {
        let repository = SqliteWorkspaceRepository::new(self.pool.clone());
        let rows = repository.list_workspaces().await?;

        rows.into_iter()
            .map(|row| {
                row_to_view(
                    row,
                    WorkspaceAvailability::Unknown {
                        reason: WorkspaceCheckFailure::NotChecked,
                    },
                )
            })
            .collect()
    }

    pub async fn get_workspace(&self, workspace_id: &str) -> Result<Option<WorkspaceView>> {
        let repository = SqliteWorkspaceRepository::new(self.pool.clone());
        let row = repository.get_workspace(workspace_id).await?;

        let Some(row) = row else { return Ok(None) };
        let config = self.workspace_browser.clone();
        tokio::task::spawn_blocking(move || {
            let availability = check_workspace_availability(config, &row.canonical_path);
            row_to_view(row, availability).map(Some)
        })
        .await
        .map_err(|error| Error::Domain(format!("workspace availability task failed: {error}")))?
    }
}
