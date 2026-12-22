mod updates;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use pontia_core::{Error, Result};
use pontia_runtime::client_operations::LaunchOptions;
use pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use std::{collections::BTreeSet, io, path::Path};
pub use updates::{UpdateCheck, Upgrade};
use uuid::Uuid;

use crate::{
    client_contract::{
        ClientConfiguration, ClientDetection, ClientSetup, DetectionContext, DetectionStatus,
        ModelContext,
        install::{AuthGuidance, InstallMethod, InstallProvenance, InstallSpec},
    },
    clients::ClientRegistry,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentClientDetails {
    pub id: String,
    pub client_type: String,
    pub client_key: String,
    pub name: String,
    pub short_id: String,
    pub enabled: bool,
    pub detection: ClientDetection,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<ClientSetup>,
    pub setup_command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<AgentClientInstallDetails>,
    pub update_check: UpdateCheck,
    pub upgrade: Upgrade,
    pub has_record: bool,
    /// Pontia manages this entry's authentication. Performs no I/O.
    pub auth_supported: bool,
    #[serde(default)]
    pub quota_supported: bool,
    #[serde(default)]
    pub default_model_editable: bool,
    pub version: Option<String>,
    pub version_checked_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentClientInstallDetails {
    pub supported: bool,
    pub provenance: InstallProvenance,
    pub available_actions: Vec<String>,
    pub methods: Vec<AgentClientInstallMethod>,
    pub auth: AuthGuidance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentClientInstallMethod {
    #[serde(flatten)]
    pub method: InstallMethod,
    pub ready: bool,
}

impl From<InstallSpec> for AgentClientInstallDetails {
    fn from(spec: InstallSpec) -> Self {
        let available_actions = if spec.provenance == InstallProvenance::NotInstalled {
            vec!["install".into()]
        } else {
            Vec::new()
        };
        Self {
            supported: true,
            provenance: spec.provenance,
            available_actions,
            methods: spec
                .methods
                .into_iter()
                .map(|method| AgentClientInstallMethod {
                    ready: method.ready(),
                    method,
                })
                .collect(),
            auth: spec.auth,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AgentClientOperationView {
    #[serde(flatten)]
    pub operation: pontia_runtime::client_operations::OperationState,
    pub log_size: u64,
    pub output_offset: u64,
    pub next_offset: u64,
    pub output: String,
}

impl AgentClientOperationView {
    pub fn finished(&self) -> bool {
        self.operation.status != pontia_runtime::client_operations::Status::Running
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClientOperationStartError {
    #[error(transparent)]
    Control(#[from] Error),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    ActionUnavailable(String),
    #[error("{0}")]
    AlreadyInstalled(String),
    #[error("{0}")]
    PrerequisiteMissing(String),
    #[error("{0}")]
    InProgress(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AgentClientModels {
    pub models: Vec<crate::sessions::SessionModel>,
    pub default_model: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct CachedModelCatalog {
    #[serde(flatten)]
    pub catalog: AgentClientModels,
    pub native_efforts: crate::client_contract::model_settings::NativeEfforts,
    pub version: Option<String>,
    pub fetched_at: i64,
}

#[derive(Clone)]
struct LocalInspection {
    install: Option<InstallSpec>,
    setup: ClientSetup,
    inspected_at: std::time::Instant,
}

type Inspections = std::sync::Arc<
    tokio::sync::RwLock<std::collections::HashMap<(String, String), LocalInspection>>,
>;

/// Management settings are not evidence of client installation, connection, or execution.
#[derive(Clone)]
pub struct AgentClientService {
    repository: SqliteAgentClientRepository,
    inspections: Inspections,
    probing: std::sync::Arc<tokio::sync::Mutex<()>>,
    clients: ClientRegistry,
    changes: Option<crate::ControlChanges>,
}

/// Enable the selected Agent Clients during setup while pontiad is stopped.
pub async fn enable_offline<'a>(
    config: &pontia_config::AppConfig,
    registry: ClientRegistry,
    selected: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<()> {
    let db = pontia_storage_sqlite::connect_sqlite(&config.database_url).await?;
    if config.run_migrations {
        pontia_storage_sqlite::run_migrations(&db).await?;
    }
    let clients = AgentClientService::new(db, registry);
    for (client, key) in selected {
        clients.save(client, key, true).await?;
    }
    Ok(())
}

impl AgentClientService {
    pub fn new(pool: SqlitePool, clients: ClientRegistry) -> Self {
        Self {
            repository: SqliteAgentClientRepository::new(pool),
            inspections: Default::default(),
            probing: Default::default(),
            clients,
            changes: None,
        }
    }

    pub fn with_control_changes(
        pool: SqlitePool,
        clients: ClientRegistry,
        changes: crate::ControlChanges,
    ) -> Self {
        Self {
            changes: Some(changes),
            ..Self::new(pool, clients)
        }
    }

    /// Apply each enabled client's directory trust operation to the selected path.
    pub async fn trust_directory(&self, directory: &Path) -> Result<()> {
        let directory = directory.canonicalize()?;
        if !directory.is_dir() {
            return Err(Error::Domain("Directory trust requires a directory".into()));
        }
        for entry in self
            .repository
            .list()
            .await?
            .into_iter()
            .filter(|row| row.enabled)
        {
            self.configuration(&entry.client_type)?
                .trust_directory(&entry.client_key, &directory)
                .await?;
        }
        Ok(())
    }

    pub fn initialize_private_directory(&self, directory: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(directory)?;
        for file in self
            .clients
            .registrations()
            .filter_map(|entry| entry.configuration.as_ref())
            .flat_map(|config| config.private_directory_files())
        {
            file.install(directory)?;
        }
        Ok(())
    }

    fn configuration(&self, client: &str) -> Result<&dyn ClientConfiguration> {
        self.clients
            .get(client)
            .and_then(|entry| entry.configuration.as_deref())
            .ok_or_else(|| {
                Error::Unsupported(format!("Client configuration unavailable: {client}"))
            })
    }

    pub async fn list(&self, context: &DetectionContext<'_>) -> Result<Vec<AgentClientDetails>> {
        let identities = self.identities().await?;
        let mut result = Vec::new();
        for (client, key) in identities {
            result.push(self.listed_details(&client, &key, context).await?);
        }
        Ok(result)
    }

    pub async fn identities(&self) -> Result<BTreeSet<(String, String)>> {
        let mut identities = BTreeSet::new();
        for entry in self.clients.registrations() {
            if let Some(configuration) = &entry.configuration {
                for key in configuration.keys() {
                    identities.insert((entry.spec.client_type.to_string(), key));
                }
            }
        }
        Ok(identities)
    }

    async fn enabled_identities(&self) -> Result<BTreeSet<(String, String)>> {
        let mut entries = self.identities().await?;
        let enabled: BTreeSet<_> = self
            .repository
            .list()
            .await?
            .into_iter()
            .filter(|row| row.enabled)
            .map(|row| (row.client_type, row.client_key))
            .collect();
        entries.retain(|identity| enabled.contains(identity));
        Ok(entries)
    }

    pub async fn warm_inspections(&self, context: &DetectionContext<'_>) -> Result<()> {
        for (client, key) in self.enabled_identities().await? {
            self.inspection(&client, &key, context, true).await;
        }
        Ok(())
    }

    pub async fn get(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
    ) -> Result<AgentClientDetails> {
        self.details(client, key, context, false).await
    }

    async fn inspection(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
        cached: bool,
    ) -> LocalInspection {
        let identity = (client.to_owned(), key.to_owned());
        if cached && let Some(snapshot) = self.inspections.read().await.get(&identity) {
            return snapshot.clone();
        }
        let inspection = self.inspect_local(client, key, context, false).await;
        self.inspections
            .write()
            .await
            .insert(identity, inspection.clone());
        inspection
    }

    async fn inspect_local(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
        passive: bool,
    ) -> LocalInspection {
        let setup = match self.clients.integration(client, key) {
            Some(integration) => {
                let check = if passive {
                    integration.detect_setup_passive(context)
                } else {
                    integration.detect_setup(context)
                };
                check
                    .await
                    .unwrap_or_else(|e| ClientSetup::Unknown(e.to_string()))
            }
            None => ClientSetup::NotRequired,
        };
        let install = self.clients.installer(client, key).map(|installer| {
            if passive {
                installer.inspect_passive(context)
            } else {
                installer.inspect(context)
            }
        });
        LocalInspection {
            install,
            setup,
            inspected_at: std::time::Instant::now(),
        }
    }

    pub async fn listed_details(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
    ) -> Result<AgentClientDetails> {
        self.details(client, key, context, true).await
    }

    async fn details(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
        cached: bool,
    ) -> Result<AgentClientDetails> {
        let configuration = self
            .configuration(client)
            .map_err(|_| Error::NotFound(format!("Client not found: {client}")))?;
        let record = self.repository.get(client, key).await?;
        if !configuration.keys().iter().any(|known| known == key) {
            return Err(Error::NotFound("Client entry not found".into()));
        }
        let effective = configuration.resolve(key)?;
        let (name, short_id) = configuration.presentation(key, &effective);
        let integration = self.clients.integration(client, key);
        let installer = self.clients.installer(client, key);
        let enabled = record.as_ref().is_some_and(|row| row.enabled);
        let LocalInspection {
            install: spec,
            setup,
            ..
        } = if cached && !enabled {
            self.inspect_local(client, key, context, true).await
        } else {
            self.inspection(client, key, context, cached).await
        };
        let reason = installer
            .as_ref()
            .map_or("Update management is unavailable for this client", |i| {
                i.unavailable_reason()
            });
        let mut upgrade = Upgrade {
            unavailable_reason: Some(reason.into()),
            ..Default::default()
        };
        let mut url = None;
        if let (Some(installer), Some(spec)) = (&installer, &spec) {
            url = installer.latest_url(context);
            upgrade.unavailable_reason = installer.upgrade_method(spec).err();
            upgrade.supported = upgrade.unavailable_reason.is_none();
            if installer.service_restart().is_some() && (url.is_some() || upgrade.supported) {
                upgrade.active_session_count = Some(self.repository.active_sessions(client).await?);
            }
        }
        let install = spec.map(|spec| {
            let mut install = AgentClientInstallDetails::from(spec);
            if upgrade.supported {
                install.available_actions.push("upgrade".into());
            }
            install
        });
        let (version, version_checked_at) = self.repository.local_version(client, key).await?;
        let registration = self.clients.get(client);
        Ok(AgentClientDetails {
            id: URL_SAFE_NO_PAD.encode(serde_json::to_vec(&(client, key))?),
            client_type: client.into(),
            client_key: key.into(),
            name,
            short_id,
            setup: Some(setup),
            setup_command: integration
                .map(|integration| format!("pontia setup {}", integration.setup_name())),
            install,
            enabled,
            has_record: record.is_some(),
            quota_supported: registration
                .and_then(|r| r.quota.as_ref())
                .is_some_and(|quota| quota.supports_quota(key)),
            default_model_editable: configuration.supports_default_model(key),
            auth_supported: registration
                .and_then(|registration| registration.auth.as_ref())
                .is_some_and(|auth| auth.supports_auth(key)),
            detection: configuration.detect(&effective, context),
            update_check: self
                .update_metadata(client, key, url.as_deref(), reason, version.as_deref())
                .await?,
            upgrade,
            version,
            version_checked_at,
            created_at: record.as_ref().map(|row| row.created_at.clone()),
            updated_at: record.map(|row| row.updated_at),
        })
    }

    pub async fn probe_version(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
        force: bool,
    ) -> Result<()> {
        let configuration = self.configuration(client)?;
        configuration.resolve(key)?;
        let started = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .expect("current UTC timestamp");
        if self
            .repository
            .begin_version_check(client, key, &started, force)
            .await?
            && let Some(version) = configuration.probe_version(key, context).await?
        {
            self.repository
                .record_version(client, key, &started, &version)
                .await?;
        }
        Ok(())
    }

    pub async fn probe_detected(self, home: std::path::PathBuf, at_startup: bool) {
        let Ok(_guard) = self.probing.try_lock() else {
            return;
        };
        let entries = match self.enabled_identities().await {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, "Cannot list clients for probing");
                return;
            }
        };
        let vars = std::env::vars().collect();
        let context = DetectionContext {
            vars: &vars,
            pontia_home: &home,
        };
        for (client, key) in &entries {
            let refresh = self
                .inspections
                .read()
                .await
                .get(&(client.clone(), key.clone()))
                .is_none_or(|local| {
                    local.inspected_at.elapsed() >= std::time::Duration::from_secs(900)
                });
            if refresh {
                self.inspection(client, key, &context, false).await;
            }

            let Ok(config) = self.configuration(client) else {
                continue;
            };
            let Ok(effective) = config.resolve(key) else {
                continue;
            };
            if let Err(error) = self.check_update(client, key, &context, false).await {
                tracing::warn!(%error, %client, %key, "Cannot check latest version");
            }
            if config.detect(&effective, &context).status != DetectionStatus::Detected {
                continue;
            }
            if let Err(error) = self.probe_version(client, key, &context, at_startup).await {
                tracing::warn!(%error, %client, %key, "Cannot check client version");
            }
            if at_startup
                && config.supports_startup_model()
                && let Err(error) = self
                    .model_catalog(client, key, ModelContext::global(&home, &vars), true)
                    .await
            {
                tracing::warn!(%error, %client, %key, "Cannot preload client models");
            }
        }
    }

    pub async fn quota(
        &self,
        client: &str,
        key: &str,
        context: &DetectionContext<'_>,
    ) -> Result<crate::client_contract::quota::ClientQuotaSnapshot> {
        let registration = self
            .clients
            .get(client)
            .ok_or_else(|| Error::NotFound(format!("Client not found: {client}")))?;
        if !registration
            .configuration
            .as_ref()
            .is_some_and(|config| config.keys().iter().any(|known| known == key))
        {
            return Err(Error::NotFound("Client entry not found".into()));
        }
        let outcome = match &registration.quota {
            Some(quota) => quota.fetch(key, context).await?,
            None => crate::client_contract::quota::QuotaFetchOutcome::unsupported(client, key),
        };
        Ok(outcome.into_snapshot(client, key))
    }

    pub async fn resolve(&self, client: &str, key: &str) -> Result<Value> {
        self.configuration(client)?.resolve(key)
    }

    pub async fn list_models(
        &self,
        client: &str,
        key: &str,
        context: ModelContext<'_>,
    ) -> Result<AgentClientModels> {
        let configuration = self.configuration(client)?;
        let effective = self
            .for_creation_key(client, key)
            .await?
            .expect("client has configuration");
        configuration.list_models(&effective, context).await
    }

    pub async fn set_default_model(
        &self,
        client: &str,
        key: &str,
        id: &str,
        requested: Option<Option<&str>>,
        context: ModelContext<'_>,
    ) -> Result<CachedModelCatalog> {
        let catalog = self.model_catalog(client, key, context, true).await?;
        let model = catalog
            .catalog
            .models
            .iter()
            .find(|model| model.id == id)
            .ok_or_else(|| {
                Error::Domain(format!("Model {id} is unavailable for {client}/{key}"))
            })?;
        let native = catalog.native_efforts.get(id);
        let effort = match requested {
            None => native.and_then(|entry| entry.configured.as_deref()),
            Some(None) => None,
            Some(Some(value))
                if native
                    .is_some_and(|entry| entry.choices.iter().any(|choice| choice == value)) =>
            {
                Some(value)
            }
            Some(Some(value)) => {
                return Err(Error::Domain(format!(
                    "Cannot persist reasoning effort {value} for {id}"
                )));
            }
        };
        self.configuration(client)?
            .set_default_model(key, model, effort, context)
            .await?;
        self.repository.clear_model_catalog(client, key).await?;
        let refreshed = self.model_catalog(client, key, context, false).await?;
        let actual = refreshed.catalog.default_model.as_deref();
        if client == "pi" && actual != Some(id) {
            return Err(Error::Domain(format!(
                "Requested Pi default model {id}, but Pi reported {} after saving settings",
                actual.unwrap_or("no default model")
            )));
        }
        Ok(refreshed)
    }

    pub async fn model_catalog(
        &self,
        client: &str,
        key: &str,
        context: ModelContext<'_>,
        prefer_cache: bool,
    ) -> Result<CachedModelCatalog> {
        self.model_catalog_with_workspace(
            client,
            key,
            context.pontia_home,
            context.vars,
            prefer_cache,
            async { Ok(context.workspace_dir.map(Path::to_owned)) },
        )
        .await
    }

    pub async fn model_catalog_with_workspace(
        &self,
        client: &str,
        key: &str,
        pontia_home: &Path,
        vars: &std::collections::HashMap<String, String>,
        prefer_cache: bool,
        workspace_dir: impl Future<Output = Result<Option<std::path::PathBuf>>>,
    ) -> Result<CachedModelCatalog> {
        let configuration = self.configuration(client)?;
        let effective = self
            .for_creation_key(client, key)
            .await?
            .expect("client has configuration");
        if prefer_cache
            && let Some(saved) = self.repository.model_catalog(client, key).await?
            && let Ok(catalog) = serde_json::from_str(&saved)
        {
            return Ok(catalog);
        }
        let workspace_dir = workspace_dir.await?;
        let context = ModelContext {
            pontia_home,
            vars,
            workspace_dir: workspace_dir.as_deref(),
        };
        let version = self
            .repository
            .get(client, key)
            .await?
            .and_then(|row| row.version);
        let fetched_at =
            (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
        let catalog = configuration.list_models(&effective, context).await?;
        let native_efforts = configuration
            .native_efforts(key, &catalog.models, context)
            .await?;
        let entry = CachedModelCatalog {
            catalog,
            native_efforts,
            version,
            fetched_at,
        };
        self.repository
            .save_model_catalog(
                client,
                key,
                entry.version.as_deref(),
                &serde_json::to_string(&entry)?,
                fetched_at,
            )
            .await?;
        Ok(entry)
    }

    pub async fn validate_model_selection(
        &self,
        client: &str,
        key: &str,
        model: &str,
        reasoning_effort: Option<&str>,
        pontia_home: &std::path::Path,
    ) -> Result<()> {
        let configuration = self.configuration(client)?;
        if reasoning_effort.is_some() && !configuration.supports_startup_reasoning_effort() {
            return Err(Error::Unsupported(format!(
                "Client {client}/{key} cannot set reasoning effort"
            )));
        }
        let catalog = self
            .model_catalog(
                client,
                key,
                ModelContext::global(pontia_home, &std::env::vars().collect()),
                true,
            )
            .await?
            .catalog;
        let entry = catalog
            .models
            .iter()
            .find(|entry| entry.id == model)
            .ok_or_else(|| {
                Error::Domain(format!("Model {model} is unavailable for {client}/{key}"))
            })?;
        if let Some(effort) = reasoning_effort
            && !entry
                .reasoning_efforts
                .iter()
                .any(|option| option.id == effort)
        {
            return Err(Error::Domain(format!(
                "Reasoning effort {effort} is unavailable for model {model}"
            )));
        }
        Ok(())
    }

    pub async fn save(&self, client: &str, key: &str, enabled: bool) -> Result<()> {
        self.configuration(client)?
            .resolve(key)
            .map_err(|error| Error::Domain(error.to_string()))?;
        self.repository.save(client, key, enabled).await?;
        if let Some(changes) = &self.changes {
            changes.client_configuration_changed(client);
        }
        Ok(())
    }

    pub async fn delete(&self, client: &str, key: &str) -> Result<()> {
        self.repository.delete(client, key).await?;
        if let Some(changes) = &self.changes {
            changes.client_configuration_changed(client);
        }
        Ok(())
    }

    pub async fn start_operation(
        &self,
        home: std::path::PathBuf,
        client: &str,
        key: &str,
        method_id: Option<&str>,
        options: LaunchOptions,
    ) -> std::result::Result<AgentClientOperationView, ClientOperationStartError> {
        let vars = std::env::vars().collect();
        let context = DetectionContext {
            vars: &vars,
            pontia_home: &home,
        };
        let details = self.get(client, key, &context).await?;
        let (selector, method_id) = if matches!(options, LaunchOptions::Setup) {
            let integration = self.clients.integration(client, key).ok_or_else(|| {
                ClientOperationStartError::Unsupported(
                    "Setup is unavailable for this client".into(),
                )
            })?;
            (integration.client_type().to_owned(), None)
        } else {
            let installer = self.clients.installer(client, key).ok_or_else(|| {
                ClientOperationStartError::Unsupported(
                    "Installation is unavailable for this client".into(),
                )
            })?;
            let spec = installer.inspect(&context);
            if matches!(options, LaunchOptions::Upgrade { .. }) {
                installer
                    .upgrade_method(&spec)
                    .map_err(ClientOperationStartError::ActionUnavailable)?;
            }
            if matches!(options, LaunchOptions::Install { .. })
                && spec.provenance != InstallProvenance::NotInstalled
            {
                return Err(ClientOperationStartError::AlreadyInstalled(
                    "Client is already installed".into(),
                ));
            }
            let method = spec.select_method(method_id).ok_or_else(|| {
                ClientOperationStartError::Unsupported(format!(
                    "No matching installation method: {}",
                    method_id.unwrap_or("recommended")
                ))
            })?;
            if !method.ready() {
                let missing = method
                    .prerequisites
                    .iter()
                    .filter(|prerequisite| prerequisite.required && !prerequisite.satisfied)
                    .map(|prerequisite| {
                        prerequisite
                            .missing_hint
                            .as_deref()
                            .unwrap_or(&prerequisite.label)
                    })
                    .collect::<Vec<_>>();
                return Err(ClientOperationStartError::PrerequisiteMissing(
                    if missing.is_empty() {
                        "Installation method is unavailable on this platform".into()
                    } else {
                        missing.join("\n")
                    },
                ));
            }
            (details.short_id, Some(method.id.clone()))
        };
        let cli = std::env::current_exe()?.with_file_name("pontia");
        let operation_home = home.clone();
        let operation = tokio::task::spawn_blocking(move || {
            pontia_runtime::client_operations::start(
                &operation_home,
                &cli,
                &selector,
                method_id.as_deref(),
                options,
            )
        })
        .await
        .map_err(|error| io::Error::other(error.to_string()))?
        .map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock {
                ClientOperationStartError::InProgress(error.to_string())
            } else {
                ClientOperationStartError::Io(error)
            }
        })?;
        operation_view(&home, operation.id, Some(0), 64 * 1024)
            .await
            .map_err(ClientOperationStartError::from)
    }

    pub async fn latest_operation(
        home: std::path::PathBuf,
        tail_bytes: u64,
    ) -> Result<Option<AgentClientOperationView>> {
        let id = tokio::task::spawn_blocking({
            let home = home.clone();
            move || pontia_runtime::client_operations::latest(&home)
        })
        .await
        .map_err(|error| Error::Domain(error.to_string()))??
        .map(|operation| operation.id);
        match id {
            Some(id) => Ok(Some(operation_view(&home, id, None, tail_bytes).await?)),
            None => Ok(None),
        }
    }

    pub async fn operation(
        home: std::path::PathBuf,
        id: Uuid,
        offset: Option<u64>,
    ) -> Result<AgentClientOperationView> {
        operation_view(&home, id, offset, 64 * 1024).await
    }

    pub async fn cancel_operation(
        home: std::path::PathBuf,
        id: Uuid,
    ) -> Result<AgentClientOperationView> {
        let operation_home = home.clone();
        tokio::task::spawn_blocking(move || {
            pontia_runtime::client_operations::cancel(&operation_home, id)
        })
        .await
        .map_err(|error| Error::Domain(error.to_string()))?
        .map_err(operation_error)?;
        operation_view(&home, id, None, 64 * 1024).await
    }

    /// Read once before creating any durable Session or launching a runtime. Existing
    /// Session control and recovery deliberately do not use this admission check.
    pub async fn for_creation(&self, client: &str, metadata: &Value) -> Result<Option<Value>> {
        let entry = self
            .clients
            .get(client)
            .ok_or_else(|| Error::Domain(format!("Unknown client: {client}")))?;
        let key = match &entry.configuration {
            Some(configuration) => configuration.key(metadata)?,
            None => "default".into(),
        };
        self.for_creation_key(client, &key).await
    }

    pub(crate) async fn for_creation_key(&self, client: &str, key: &str) -> Result<Option<Value>> {
        let entry = self
            .clients
            .get(client)
            .ok_or_else(|| Error::Domain(format!("Unknown client: {client}")))?;
        if let Some(configuration) = &entry.configuration
            && !configuration.keys().iter().any(|defined| defined == key)
        {
            return Err(Error::Domain(format!(
                "Unknown client configuration: {client}/{key}"
            )));
        }
        let record = self.repository.get(client, key).await?;
        if record.as_ref().is_none_or(|row| !row.enabled) {
            return Err(Error::Conflict {
                code: "client_disabled",
                message: format!("Client {client}/{key} is disabled"),
            });
        }
        entry
            .configuration
            .as_ref()
            .map(|configuration| configuration.resolve(key))
            .transpose()
    }
}

async fn operation_view(
    home: &Path,
    id: Uuid,
    offset: Option<u64>,
    tail_bytes: u64,
) -> Result<AgentClientOperationView> {
    let home = home.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let operation = pontia_runtime::client_operations::state(&home, id)?;
        let log_size = pontia_runtime::client_operations::log_size(&home, id)?;
        let output_offset = offset
            .unwrap_or_else(|| log_size.saturating_sub(tail_bytes.min(64 * 1024)))
            .min(log_size);
        let bytes = pontia_runtime::client_operations::read_log(&home, id, output_offset)?;
        let next_offset = output_offset + bytes.len() as u64;
        Ok(AgentClientOperationView {
            operation,
            log_size,
            output_offset,
            next_offset,
            output: String::from_utf8_lossy(&bytes).into_owned(),
        })
    })
    .await
    .map_err(|error| Error::Domain(error.to_string()))?
    .map_err(operation_error)
}

fn operation_error(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::NotFound => Error::NotFound("Client operation not found".into()),
        io::ErrorKind::Other => Error::StateConflict(error.to_string()),
        _ => Error::Io(error),
    }
}
