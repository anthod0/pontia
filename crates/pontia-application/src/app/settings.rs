use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Mutex, watch};

pub struct SystemSettings {
    pontia_home: PathBuf,
    write_lock: Arc<Mutex<()>>,
    cowork_enabled: watch::Sender<bool>,
}

impl SystemSettings {
    pub(super) fn new(pontia_home: PathBuf, enabled: bool) -> Self {
        Self {
            pontia_home,
            write_lock: Arc::default(),
            cowork_enabled: watch::Sender::new(enabled),
        }
    }

    pub fn cowork_enabled(&self) -> watch::Receiver<bool> {
        self.cowork_enabled.subscribe()
    }

    pub async fn set_cowork_enabled(&self, enabled: bool) -> Result<(), String> {
        let guard = self.write_lock.clone().lock_owned().await;
        let home = self.pontia_home.clone();
        let sender = self.cowork_enabled.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            pontia_config::set_cowork_enabled(&home, enabled)?;
            sender.send_replace(enabled);
            Ok(())
        })
        .await
        .map_err(|err| err.to_string())?
    }
}
