use pontia_embed::{AssetManager, EmbedWorkerSupervisor};
use pontia_memory_index::semantic::{
    BackfillAction, BackfillError, SemanticIndexCoordinator, SemanticSearch,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
};

#[derive(Clone, serde::Serialize)]
pub struct Assets {
    state: &'static str,
    downloaded_bytes: u64,
    total_bytes: u64,
    pub error: Option<String>,
}

impl Assets {
    fn new(state: &'static str) -> Self {
        Self {
            state,
            downloaded_bytes: 0,
            total_bytes: 0,
            error: None,
        }
    }
}

#[derive(Default)]
struct Download(Option<JoinHandle<()>>);

impl Drop for Download {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}

#[derive(Clone)]
pub struct SystemSettings {
    pontia_home: PathBuf,
    write_lock: Arc<Mutex<Download>>,
    cowork_enabled: watch::Sender<bool>,
    semantic_enabled: watch::Sender<bool>,
    assets: watch::Sender<Assets>,
    index: SemanticIndexCoordinator,
}

impl SystemSettings {
    pub(super) fn new(
        pontia_home: PathBuf,
        enabled: bool,
        index: SemanticIndexCoordinator,
    ) -> Self {
        Self {
            pontia_home,
            write_lock: Arc::default(),
            cowork_enabled: watch::Sender::new(enabled),
            semantic_enabled: watch::Sender::new(false),
            assets: watch::Sender::new(Assets::new("disabled")),
            index,
        }
    }

    pub fn index(&self) -> &SemanticIndexCoordinator {
        &self.index
    }

    pub fn cowork_enabled(&self) -> watch::Receiver<bool> {
        self.cowork_enabled.subscribe()
    }

    pub fn semantic_enabled(&self) -> watch::Receiver<bool> {
        self.semantic_enabled.subscribe()
    }

    pub fn assets(&self) -> watch::Receiver<Assets> {
        self.assets.subscribe()
    }

    pub async fn initialize_semantic(&self, enabled: bool) -> Result<(), String> {
        let mut task = self.write_lock.lock().await;
        self.configure(&mut task, enabled).await
    }

    pub async fn update(&self, cowork: Option<bool>, semantic: Option<bool>) -> Result<(), String> {
        let settings = self.clone();
        // Finish applying a persisted change even if the HTTP client disconnects.
        tokio::spawn(async move {
            let mut task = settings.write_lock.lock().await;
            settings.persist(cowork, semantic).await?;
            if let Some(enabled) = semantic
                && (enabled != *settings.semantic_enabled.borrow()
                    || settings.assets.borrow().state == "failed")
            {
                settings.configure(&mut task, enabled).await?;
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn persist(&self, cowork: Option<bool>, semantic: Option<bool>) -> Result<(), String> {
        let home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            pontia_config::set_system_settings(&home, cowork, semantic)
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(enabled) = cowork {
            self.cowork_enabled.send_replace(enabled);
        }
        Ok(())
    }

    async fn configure(&self, task: &mut Download, enabled: bool) -> Result<(), String> {
        if let Some(old) = task.0.take() {
            old.abort();
            let _ = old.await;
        }
        let search = if enabled {
            SemanticSearch::WaitingForAssets
        } else {
            SemanticSearch::Disabled
        };
        let result = self.index.configure(search).await;
        self.semantic_enabled.send_replace(enabled);
        self.assets
            .send_replace(Assets::new(if enabled { "checking" } else { "disabled" }));
        result.map_err(|e| e.to_string())?;
        if enabled {
            let home = self.pontia_home.clone();
            let assets = self.assets.clone();
            let index = self.index.clone();
            task.0 = Some(tokio::spawn(async move {
                let result = prepare(home, &assets, index).await;
                assets.send_modify(|a| match result {
                    Ok(()) => a.state = "ready",
                    Err(error) => {
                        a.state = "failed";
                        a.error = Some(error);
                    }
                });
            }));
        }
        Ok(())
    }

    pub async fn backfill(&self, action: BackfillAction) -> Result<(), BackfillError> {
        let _guard = self.write_lock.lock().await;
        self.index.backfill(action).await
    }

    pub async fn purge_semantic(&self) -> Result<(), String> {
        let settings = self.clone();
        tokio::spawn(async move {
            let mut task = settings.write_lock.lock().await;
            if *settings.semantic_enabled.borrow() {
                settings.persist(None, Some(false)).await?;
            }
            settings.configure(&mut task, false).await?;
            settings.index.purge().await.map_err(|e| e.to_string())?;
            let home = settings.pontia_home;
            let result = tokio::task::spawn_blocking(move || pontia_embed::purge_assets(&home))
                .await
                .map_err(|e| e.to_string())?;
            settings.assets.send_replace(Assets::new("disabled"));
            result.map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn asset_bytes(&self) -> Result<u64, String> {
        let home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || pontia_embed::asset_bytes(&home))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
}

async fn prepare(
    home: PathBuf,
    assets: &watch::Sender<Assets>,
    index: SemanticIndexCoordinator,
) -> Result<(), String> {
    let manager = AssetManager::new(home.clone()).map_err(|e| e.to_string())?;
    let mut last = None;
    manager
        .ensure_ready(|done, total| {
            if done == total || last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(1))
            {
                assets.send_replace(Assets {
                    state: "downloading",
                    downloaded_bytes: done,
                    total_bytes: total,
                    error: None,
                });
                last = Some(Instant::now());
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    let worker = EmbedWorkerSupervisor::new(home, None).map_err(|e| e.to_string())?;
    index
        .configure(SemanticSearch::Ready(worker))
        .await
        .map_err(|e| e.to_string())
}
