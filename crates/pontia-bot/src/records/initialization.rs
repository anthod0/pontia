use std::{fs, io::ErrorKind, path::Path};

use pontia_core::{Error, Result, private_fs};

use super::BotService;

impl BotService {
    /// Prepare the Bot's persistent launch directory.
    pub async fn initialize(&self, bot_id: &str) -> Result<()> {
        let _guard = self.initialization_gate.lock().await;
        let directory = self.directory(bot_id).await?;
        let clients = self.clients.clone();
        tokio::task::spawn_blocking(move || clients.initialize_private_directory(&directory))
            .await
            .map_err(|error| Error::Domain(error.to_string()))??;
        self.migrate_shared_instructions_locked().await
    }

    pub async fn migrate_shared_instructions(&self) -> Result<()> {
        let _guard = self.initialization_gate.lock().await;
        self.migrate_shared_instructions_locked().await
    }

    async fn migrate_shared_instructions_locked(&self) -> Result<()> {
        let root = self.home.join("bot");
        let source = root.join("USER.md");
        match tokio::fs::symlink_metadata(&source).await {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    format!("Expected a regular file: {}", source.display()),
                )
                .into());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
        let text = tokio::fs::read_to_string(&source).await?;
        if !text.trim().is_empty() {
            let bots = self.list().await?;
            if bots.is_empty() {
                // Keep the only copy until the first Bot has somewhere to receive it.
                return Ok(());
            }
            let section = format!("## Migrated shared instructions\n\n{text}");
            tokio::task::spawn_blocking(move || -> Result<()> {
                for bot in bots {
                    append_instructions(&root.join(bot.bot_id), &section)?;
                }
                Ok(())
            })
            .await
            .map_err(|error| Error::Domain(error.to_string()))??;
        }
        tokio::fs::remove_file(source).await?;
        Ok(())
    }
}

fn append_instructions(directory: &Path, section: &str) -> Result<()> {
    if directory.is_symlink() {
        return Err(Error::Domain(format!(
            "Bot directory is a symlink: {}",
            directory.display()
        )));
    }
    let path = directory.join("AGENTS.md");
    if path.is_symlink() {
        return Err(Error::Domain(format!(
            "Bot instructions are a symlink: {}",
            path.display()
        )));
    }
    let mut current = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    if current.contains(section) {
        return Ok(());
    }
    if !current.is_empty() {
        if !current.ends_with('\n') {
            current.push('\n');
        }
        current.push('\n');
    }
    current.push_str(section);
    private_fs::atomic_write(&path, current.as_bytes()).map_err(Error::Domain)
}
