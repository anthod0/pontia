use std::path::PathBuf;

pub struct PreparedUpdate(pontia_update::PreparedUpdate);

pub async fn prepare() -> Result<Option<PreparedUpdate>, String> {
    pontia_update::prepare(
        "pontia",
        &["pontia", "pontiad"],
        Some(pontia_version::version()),
    )
    .await
    .map(|update| update.map(PreparedUpdate))
}

impl PreparedUpdate {
    pub fn product_version(&self) -> &str {
        self.0.product_version()
    }

    pub fn daemon_path(&self) -> PathBuf {
        self.0.directory().join("pontiad")
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn ensure_no_unmanaged_daemon(&self) -> Result<(), String> {
        pontia_update::ensure_not_running(&self.daemon_path())
    }

    pub fn install(self, restart: impl FnMut() -> Result<(), String>) -> Result<String, String> {
        let version = self.0.product_version().to_owned();
        self.0.install(restart)?;
        Ok(version)
    }
}
