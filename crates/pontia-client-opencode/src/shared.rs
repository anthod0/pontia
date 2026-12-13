use crate::service::{ServiceHealth, ServiceManager};
use pontia_core::Result;
use serde_json::Value;
use std::{collections::HashMap, path::Path, sync::Arc};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};

#[derive(Clone)]
pub struct Shared {
    injected_manager: Option<ServiceManager>,
    manager: Arc<std::sync::Mutex<Option<ServiceManager>>>,
    pub health: ServiceHealth,
    session_locks: Arc<std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    pub pending: Arc<Mutex<HashMap<(String, String), PendingInput>>>,
    pub executions: Arc<Mutex<HashMap<String, Execution>>>,
    pub tool_names: Arc<Mutex<HashMap<(String, String), String>>>,
    pub negative_adoptions: Arc<Mutex<HashMap<String, String>>>,
    pub interactions: Arc<Mutex<crate::interactions::AssociationState>>,
    pub model_limits: Arc<Mutex<HashMap<(String, String), u64>>>,
    pub usage: Arc<Mutex<HashMap<String, Value>>>,
    pub pending_compactions: Arc<Mutex<HashMap<String, String>>>,
    pub active_compactions: Arc<Mutex<HashMap<String, ActiveCompaction>>>,
    pub observer_wakeup: Arc<Notify>,
    interaction_service:
        Arc<std::sync::OnceLock<pontia_agent_control::interactions::InteractionService>>,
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
    pub input_delivered: bool,
    pub input_message_id: Option<String>,
    pub started_at: Value,
}

#[derive(Clone, Debug)]
pub struct ActiveCompaction {
    pub operation_id: String,
    pub trigger: &'static str,
}

pub struct SessionGuard {
    native: String,
    lock: Arc<Mutex<()>>,
    locks: Arc<std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.guard.take();
        let mut locks = self
            .locks
            .lock()
            .expect("OpenCode session lock map poisoned");
        if Arc::strong_count(&self.lock) == 2
            && locks
                .get(&self.native)
                .is_some_and(|current| Arc::ptr_eq(current, &self.lock))
        {
            locks.remove(&self.native);
        }
    }
}

impl Shared {
    pub fn production(health: ServiceHealth) -> Self {
        Self {
            injected_manager: None,
            manager: Arc::new(std::sync::Mutex::new(None)),
            health,
            session_locks: Default::default(),
            pending: Default::default(),
            executions: Default::default(),
            tool_names: Default::default(),
            negative_adoptions: Default::default(),
            interactions: Default::default(),
            model_limits: Default::default(),
            usage: Default::default(),
            pending_compactions: Default::default(),
            active_compactions: Default::default(),
            observer_wakeup: Default::default(),
            interaction_service: Default::default(),
        }
    }

    pub fn with_manager(manager: ServiceManager, health: ServiceHealth) -> Self {
        Self {
            injected_manager: Some(manager),
            ..Self::production(health)
        }
    }

    pub(crate) fn settings_manager(
        &self,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> Result<ServiceManager> {
        if let Some(manager) = &self.injected_manager {
            return Ok(manager.clone());
        }
        ServiceManager::production(Some(context.pontia_home), context.vars.clone())
    }

    pub fn manager(&self) -> Result<ServiceManager> {
        self.manager_at(None)
    }

    pub fn manager_at(&self, pontia_home: Option<&Path>) -> Result<ServiceManager> {
        if let Some(manager) = &self.injected_manager {
            return Ok(manager.clone());
        }
        let mut manager = self.manager.lock().expect("OpenCode manager lock poisoned");
        if manager.is_none() {
            *manager = Some(ServiceManager::production(
                pontia_home,
                std::env::vars().collect(),
            )?);
        }
        Ok(manager.as_ref().expect("manager initialized").clone())
    }

    pub async fn lock_session(&self, native: &str) -> SessionGuard {
        let lock = self
            .session_locks
            .lock()
            .expect("OpenCode session lock map poisoned")
            .entry(native.into())
            .or_default()
            .clone();
        let guard = lock.clone().lock_owned().await;
        SessionGuard {
            native: native.into(),
            lock,
            locks: self.session_locks.clone(),
            guard: Some(guard),
        }
    }

    pub fn set_interaction_service(
        &self,
        service: pontia_agent_control::interactions::InteractionService,
    ) {
        let _ = self.interaction_service.set(service);
    }

    pub fn interaction_service(
        &self,
    ) -> Result<&pontia_agent_control::interactions::InteractionService> {
        self.interaction_service.get().ok_or_else(|| {
            pontia_core::Error::Unavailable("OpenCode interaction observer is not ready".into())
        })
    }
}
