use crate::service::{ServiceHealth, ServiceManager};
use pontia_core::Result;
use serde_json::Value;
use std::{collections::HashMap, path::Path, sync::Arc};
use tokio::sync::{Mutex, OwnedMutexGuard};

#[derive(Clone)]
pub struct Shared {
    manager: Arc<std::sync::Mutex<Option<ServiceManager>>>,
    pub health: ServiceHealth,
    session_locks: Arc<std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    pub pending: Arc<Mutex<HashMap<(String, String), PendingInput>>>,
    pub executions: Arc<Mutex<HashMap<String, Execution>>>,
    pub tool_names: Arc<Mutex<HashMap<(String, String), String>>>,
    pub negative_adoptions: Arc<Mutex<HashMap<String, String>>>,
}

#[derive(Clone, Debug)]
pub struct PendingInput {
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Execution {
    pub native_turn_id: String,
    pub stream_id: String,
    pub turn_id: Option<String>,
    pub input_summary: Option<String>,
    pub input_delivered: bool,
    pub started_at: Value,
}

impl Shared {
    pub fn production(health: ServiceHealth) -> Self {
        Self {
            manager: Arc::new(std::sync::Mutex::new(None)),
            health,
            session_locks: Default::default(),
            pending: Default::default(),
            executions: Default::default(),
            tool_names: Default::default(),
            negative_adoptions: Default::default(),
        }
    }

    pub fn with_manager(manager: ServiceManager, health: ServiceHealth) -> Self {
        let shared = Self::production(health);
        *shared
            .manager
            .lock()
            .expect("OpenCode manager lock poisoned") = Some(manager);
        shared
    }

    pub fn manager(&self) -> Result<ServiceManager> {
        self.manager_at(None)
    }

    pub fn manager_at(&self, pontia_home: Option<&Path>) -> Result<ServiceManager> {
        let mut manager = self.manager.lock().expect("OpenCode manager lock poisoned");
        if manager.is_none() {
            *manager = Some(ServiceManager::production(pontia_home)?);
        }
        Ok(manager.as_ref().expect("manager initialized").clone())
    }

    pub async fn lock_session(&self, native: &str) -> OwnedMutexGuard<()> {
        let lock = self
            .session_locks
            .lock()
            .expect("OpenCode session lock map poisoned")
            .entry(native.into())
            .or_default()
            .clone();
        lock.lock_owned().await
    }
}
