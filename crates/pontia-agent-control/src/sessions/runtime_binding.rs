use pontia_core::error::Result;
use pontia_storage_sqlite::repositories::session_runtimes::SqliteSessionRuntimeRepository;

use super::SessionCommandService;

impl SessionCommandService {
    pub(super) async fn start_command(
        &self,
        session_id: &str,
        role: Option<&str>,
    ) -> Result<Option<String>> {
        SqliteSessionRuntimeRepository::new(self.pool.clone())
            .start_command(session_id, role)
            .await
    }
}
