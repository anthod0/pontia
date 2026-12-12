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

    pub async fn workspace_metadata(&self, workspace_id: &str) -> Result<Option<WorkspaceView>> {
        let repository = SqliteWorkspaceRepository::new(self.pool.clone());
        let row = repository.get_workspace(workspace_id).await?;

        row.map(|row| {
            row_to_view(
                row,
                WorkspaceAvailability::Unknown {
                    reason: WorkspaceCheckFailure::NotChecked,
                },
            )
        })
        .transpose()
    }

    pub async fn get_workspace(&self, workspace_id: &str) -> Result<Option<WorkspaceView>> {
        let Some(workspace) = self.workspace_metadata(workspace_id).await? else {
            return Ok(None);
        };
        self.check_workspace(workspace).await.map(Some)
    }

    pub async fn check_workspace(&self, mut workspace: WorkspaceView) -> Result<WorkspaceView> {
        let config = self.workspace_browser.clone();
        tokio::task::spawn_blocking(move || {
            workspace.availability =
                check_workspace_availability(config, &workspace.canonical_path);
            workspace
        })
        .await
        .map_err(|error| Error::Domain(format!("workspace availability task failed: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn metadata_skips_availability_but_explicit_queries_still_check_it() {
        let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&db).await.unwrap();
        let root = tempfile::tempdir().unwrap();
        let (workspace, _) = crate::workspaces::upsert_canonical_workspace(
            &db,
            root.path().to_str().unwrap(),
            Some("Scheduled work"),
        )
        .await
        .unwrap();
        let queries = ControlQueryService::new(db);
        let id = &workspace.workspace_id;
        let metadata = queries.workspace_metadata(id).await.unwrap().unwrap();
        assert_eq!(metadata.name.as_deref(), Some("Scheduled work"));
        assert_eq!(
            metadata.availability,
            WorkspaceAvailability::Unknown {
                reason: WorkspaceCheckFailure::NotChecked,
            }
        );
        let checked = queries.get_workspace(id).await.unwrap().unwrap();
        assert_ne!(checked.availability, metadata.availability);
    }
}
